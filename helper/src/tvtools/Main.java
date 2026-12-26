package tvtools;

import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.PermissionInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.drawable.Drawable;
import android.os.Build;
import android.os.Looper;
import android.util.Base64;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedOutputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.PrintStream;
import java.util.List;

/**
 * Runs on the TV through app_process with shell rights and prints one JSON object per line.
 * Nothing is installed: the dex sits in /data/local/tmp and exits when the list is done.
 */
public final class Main {
    private static final int ICON_PX = 96;

    private static PrintStream out;
    private static PackageManager pm;

    public static void main(String[] args) throws Exception {
        out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        Looper.prepareMainLooper();
        pm = systemContext().getPackageManager();
        String command = args.length > 0 ? args[0] : "apps";
        switch (command) {
            case "apps":
                apps();
                break;
            case "icons":
                icons();
                break;
            case "permissions":
                permissions(args[1]);
                break;
            default:
                throw new IllegalArgumentException("unknown command " + command);
        }
        out.println("{\"end\":true}");
        out.flush();
        // System services leave threads behind that would keep the process alive.
        System.exit(0);
    }

    private static Context systemContext() throws Exception {
        Class<?> activityThread = Class.forName("android.app.ActivityThread");
        Object thread = activityThread.getMethod("systemMain").invoke(null);
        return (Context) activityThread.getMethod("getSystemContext").invoke(thread);
    }

    private static void apps() {
        int flags = PackageManager.GET_PERMISSIONS | PackageManager.MATCH_UNINSTALLED_PACKAGES
                | PackageManager.MATCH_DISABLED_COMPONENTS;
        for (PackageInfo info : pm.getInstalledPackages(flags)) {
            try {
                out.println(describe(info));
            } catch (Exception e) {
                System.err.println(info.packageName + ": " + e);
            }
        }
    }

    private static JSONObject describe(PackageInfo info) throws Exception {
        ApplicationInfo app = info.applicationInfo;
        JSONObject json = new JSONObject();
        json.put("package", info.packageName);
        if (app == null) {
            return json.put("label", info.packageName).put("installed", false);
        }
        json.put("label", String.valueOf(app.loadLabel(pm)));
        json.put("versionName", info.versionName == null ? "" : info.versionName);
        json.put("versionCode", Build.VERSION.SDK_INT >= 28 ? info.getLongVersionCode() : info.versionCode);
        json.put("system", (app.flags & ApplicationInfo.FLAG_SYSTEM) != 0);
        json.put("updatedSystem", (app.flags & ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) != 0);
        json.put("installed", (app.flags & ApplicationInfo.FLAG_INSTALLED) != 0);
        json.put("enabled", app.enabled);
        json.put("stopped", (app.flags & ApplicationInfo.FLAG_STOPPED) != 0);
        json.put("targetSdk", app.targetSdkVersion);
        json.put("firstInstall", info.firstInstallTime);
        json.put("lastUpdate", info.lastUpdateTime);
        json.put("installer", installer(info.packageName));
        json.put("tv", launchable(info.packageName, Intent.CATEGORY_LEANBACK_LAUNCHER));
        json.put("launchable", launchable(info.packageName, Intent.CATEGORY_LAUNCHER));

        JSONArray paths = new JSONArray();
        long size = 0;
        if (app.sourceDir != null) {
            paths.put(app.sourceDir);
            size += new File(app.sourceDir).length();
        }
        if (app.splitSourceDirs != null) {
            for (String split : app.splitSourceDirs) {
                paths.put(split);
                size += new File(split).length();
            }
        }
        json.put("paths", paths);
        json.put("size", size);

        JSONArray requested = new JSONArray();
        if (info.requestedPermissions != null) {
            for (String name : info.requestedPermissions) {
                requested.put(name);
            }
        }
        json.put("permissions", requested);
        return json;
    }

    private static boolean launchable(String name, String category) {
        Intent intent = new Intent(Intent.ACTION_MAIN).addCategory(category).setPackage(name);
        return !pm.queryIntentActivities(intent, 0).isEmpty();
    }

    @SuppressWarnings("deprecation")
    private static String installer(String name) {
        try {
            String installer = pm.getInstallerPackageName(name);
            return installer == null ? "" : installer;
        } catch (Exception e) {
            return "";
        }
    }

    private static void icons() {
        List<ApplicationInfo> apps = pm.getInstalledApplications(0);
        for (ApplicationInfo app : apps) {
            try {
                Drawable icon = app.loadIcon(pm);
                Bitmap bitmap = Bitmap.createBitmap(ICON_PX, ICON_PX, Bitmap.Config.ARGB_8888);
                icon.setBounds(0, 0, ICON_PX, ICON_PX);
                icon.draw(new Canvas(bitmap));
                ByteArrayOutputStream png = new ByteArrayOutputStream();
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, png);
                bitmap.recycle();
                JSONObject json = new JSONObject();
                json.put("package", app.packageName);
                json.put("icon", Base64.encodeToString(png.toByteArray(), Base64.NO_WRAP));
                out.println(json);
            } catch (Throwable e) {
                System.err.println(app.packageName + ": " + e);
            }
        }
    }

    private static void permissions(String name) throws Exception {
        PackageInfo info = pm.getPackageInfo(name, PackageManager.GET_PERMISSIONS);
        if (info.requestedPermissions == null) {
            return;
        }
        for (int i = 0; i < info.requestedPermissions.length; i++) {
            String permission = info.requestedPermissions[i];
            JSONObject json = new JSONObject();
            json.put("name", permission);
            json.put("granted", (info.requestedPermissionsFlags[i] & PackageInfo.REQUESTED_PERMISSION_GRANTED) != 0);
            json.put("label", "");
            json.put("description", "");
            json.put("changeable", false);
            try {
                PermissionInfo detail = pm.getPermissionInfo(permission, 0);
                CharSequence description = detail.loadDescription(pm);
                json.put("label", String.valueOf(detail.loadLabel(pm)));
                json.put("description", description == null ? "" : description.toString());
                int base = detail.protectionLevel & PermissionInfo.PROTECTION_MASK_BASE;
                boolean development = (detail.protectionLevel & PermissionInfo.PROTECTION_FLAG_DEVELOPMENT) != 0;
                json.put("changeable", base == PermissionInfo.PROTECTION_DANGEROUS || development);
            } catch (PackageManager.NameNotFoundException ignored) {
                // The app asks for a permission this Android version does not define.
            }
            out.println(json);
        }
    }
}
