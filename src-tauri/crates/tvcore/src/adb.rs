use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::report::{Report, Silent};

pub const DEFAULT_PORT: u16 = 5555;
const SHORT: Duration = Duration::from_secs(20);
pub const LONG: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone)]
pub struct Adb {
    exe: PathBuf,
}

#[derive(Debug)]
pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).replace("\r\n", "\n")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attached {
    pub serial: String,
    /// `device`, `unauthorized`, `offline`...
    pub state: String,
    pub model: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    Usb,
    Network,
    Emulator,
}

impl Link {
    /// adb names network devices `host:port`, or after their mDNS service when it found them by itself.
    pub fn of(serial: &str) -> Self {
        if serial.starts_with("emulator-") {
            Link::Emulator
        } else if serial.contains(':') || serial.contains("._adb") {
            Link::Network
        } else {
            Link::Usb
        }
    }
}

impl Adb {
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self { exe: exe.into() }
    }

    /// Looks at the user's choice, then our own download, then the usual places.
    pub fn locate(chosen: Option<&Path>, tools_dir: &Path) -> Result<Self> {
        let name = exe_name("adb");
        let mut candidates: Vec<PathBuf> = Vec::new();
        candidates.extend(chosen.map(Path::to_path_buf));
        candidates.push(tools_dir.join("platform-tools").join(&name));
        for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
            if let Some(sdk) = std::env::var_os(var) {
                candidates.push(Path::new(&sdk).join("platform-tools").join(&name));
            }
        }
        if let Some(path) = std::env::var_os("PATH") {
            candidates.extend(std::env::split_paths(&path).map(|dir| dir.join(&name)));
        }
        candidates
            .into_iter()
            .find(|p| p.is_file())
            .map(Adb::new)
            .ok_or(Error::AdbMissing)
    }

    pub fn exe(&self) -> &Path {
        &self.exe
    }

    pub fn version(&self) -> Result<String> {
        let text = self.run(["version"], SHORT, &Silent)?.text();
        Ok(text
            .lines()
            .find_map(|l| l.strip_prefix("Version "))
            .unwrap_or_else(|| text.lines().next().unwrap_or(""))
            .trim()
            .to_string())
    }

    pub fn device(&self, serial: impl Into<String>) -> Device {
        Device { adb: self.clone(), serial: serial.into() }
    }

    pub fn command(&self) -> Command {
        quiet(&self.exe)
    }

    pub fn run<I, S>(&self, args: I, timeout: Duration, report: &dyn Report) -> Result<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = self.command();
        command.args(args);
        run(command, timeout, report)
    }

    pub fn devices(&self) -> Result<Vec<Attached>> {
        Ok(parse_devices(&self.run(["devices", "-l"], SHORT, &Silent)?.text()))
    }

    /// Connects to `host` or `host:port` and returns the serial to use from then on.
    pub fn connect(&self, address: &str) -> Result<String> {
        let serial = normalize_address(address)?;
        let text = self.run(["connect", &serial], SHORT, &Silent)?.text();
        let lower = text.to_lowercase();
        if !lower.contains("connected to") {
            return Err(explain_connect(&serial, text.trim()));
        }
        // adb says "connected" before the TV has accepted the key.
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match self.devices()?.into_iter().find(|d| d.serial == serial).map(|d| d.state) {
                Some(state) if state == "device" => return Ok(serial),
                state if Instant::now() > deadline => {
                    return Err(match state.as_deref() {
                        Some("unauthorized") => Error::Unauthorized,
                        _ => Error::Offline,
                    })
                }
                _ => std::thread::sleep(Duration::from_millis(250)),
            }
        }
    }

    pub fn disconnect(&self, serial: &str) -> Result<()> {
        self.run(["disconnect", serial], SHORT, &Silent).map(drop)
    }

    /// Restarts the adb server and returns the device's state. On Linux the server never forgets that a USB
    /// device was not allowed, even after a udev rule was added and the device was plugged in again.
    pub fn recheck(&self, serial: &str) -> Result<Option<String>> {
        self.run(["kill-server"], SHORT, &Silent)?;
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let state = self.devices()?.into_iter().find(|d| d.serial == serial).map(|d| d.state);
            let settled = state.as_deref().is_some_and(|s| ["device", "unauthorized", "no permissions"].contains(&s));
            if settled || Instant::now() > deadline {
                return Ok(state);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Android 11+ wireless debugging: pairs with the code shown on the TV.
    pub fn pair(&self, address: &str, code: &str) -> Result<()> {
        let address = address.trim();
        if !address.contains(':') {
            return Err(Error::msg("Enter the pairing address with its port, as the TV shows it (for example 192.168.1.20:37123)."));
        }
        let code = code.trim();
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::msg("The pairing code is the 6 digits shown on the TV."));
        }
        let out = self.run(["pair", address, code], SHORT, &Silent)?;
        let text = format!("{}{}", out.text(), out.stderr);
        if text.contains("Successfully paired") {
            Ok(())
        } else {
            Err(Error::msg(format!("Pairing failed: {}", text.trim())))
        }
    }
}

#[derive(Debug, Clone)]
pub struct Device {
    pub adb: Adb,
    pub serial: String,
}

impl Device {
    pub fn run<I, S>(&self, args: I, timeout: Duration, report: &dyn Report) -> Result<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = self.adb.command();
        command.args(["-s", &self.serial]).args(args);
        let out = run(command, timeout, report)?;
        match connection_error(&out.stderr) {
            Some(error) if out.code != 0 => Err(error),
            _ => Ok(out),
        }
    }

    /// Runs a shell script on the TV. Quote every value that goes into it with [`quote`].
    pub fn script(&self, script: &str) -> Result<Output> {
        self.script_with(script, SHORT, &Silent)
    }

    pub fn script_with(&self, script: &str, timeout: Duration, report: &dyn Report) -> Result<Output> {
        self.run(["shell", script], timeout, report)
    }

    /// For scripts that change nothing: they are simply run again when the connection drops.
    pub fn read(&self, script: &str) -> Result<Output> {
        let once = || match self.script_with(script, Duration::from_secs(60), &Silent) {
            // adb ends with 255 and no message when the connection is lost during a command.
            Ok(out) if out.code == 255 && out.stderr.is_empty() => Err(Error::Offline),
            result => result,
        };
        for wait in [1, 3] {
            match once() {
                Err(Error::Offline) => std::thread::sleep(Duration::from_secs(wait)),
                result => return result,
            }
        }
        once()
    }

    /// Runs one command, quoting each argument, and turns a refusal by Android into an error.
    pub fn shell(&self, args: &[&str]) -> Result<String> {
        self.shell_with(args, SHORT, &Silent)
    }

    pub fn shell_with(&self, args: &[&str], timeout: Duration, report: &dyn Report) -> Result<String> {
        let line = args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
        checked(self.script_with(&line, timeout, report)?)
    }

    pub fn getprop(&self, name: &str) -> Result<String> {
        Ok(self.shell(&["getprop", name])?.trim().to_string())
    }

    /// The value, or `None` when Android has none stored.
    pub fn setting(&self, table: &str, key: &str) -> Result<Option<String>> {
        Ok(stored(&self.shell(&["settings", "get", table, key])?))
    }

    /// Writes the value (or removes it) and reads it back: some TVs ignore writes without an error.
    pub fn put_setting(&self, table: &str, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.shell(&["settings", "put", table, key, v])?,
            None => self.shell(&["settings", "delete", table, key])?,
        };
        let now = self.setting(table, key)?;
        if value.is_some() && !same_value(now.as_deref(), value) {
            return Err(Error::msg(format!("The TV kept its old value for {key}. Its maker may have locked this setting.")));
        }
        Ok(())
    }
}

/// Android rewrites some numbers, for example 1 as 1.0.
fn same_value(a: Option<&str>, b: Option<&str>) -> bool {
    let number = |v: Option<&str>| v.and_then(|v| v.parse::<f64>().ok());
    a == b || (number(a).is_some() && number(a) == number(b))
}

pub fn stored(raw: &str) -> Option<String> {
    let value = raw.trim();
    (!value.is_empty() && value != "null").then(|| value.to_string())
}

/// Single-quotes a value for the TV's `sh`.
pub fn quote(value: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_-./:=,+@".contains(&b);
    if !value.is_empty() && value.bytes().all(plain) {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', r"'\''"))
    }
}

/// Older TVs always report exit code 0, so the text is checked as well.
pub fn checked(out: Output) -> Result<String> {
    let text = out.text();
    let combined = format!("{}\n{}", text, out.stderr);
    let complaint = combined.lines().map(str::trim).find(|l| {
        l.starts_with("Failure") || l.starts_with("Error:") || l.starts_with("Error type") || l.starts_with("Exception occurred")
            || l.starts_with("Security exception") || l.contains("SecurityException")
    });
    if out.code == 0 && complaint.is_none() {
        return Ok(text);
    }
    let detail = combined
        .lines()
        .map(str::trim)
        .find(|l| l.contains("Exception:") || l.starts_with("Failure") || l.starts_with("Error:"))
        .or(complaint)
        .or_else(|| combined.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or("no reason given");
    Err(Error::msg(format!("The TV refused: {detail}")))
}

fn connection_error(stderr: &str) -> Option<Error> {
    let s = stderr.to_lowercase();
    if s.contains("device unauthorized") {
        Some(Error::Unauthorized)
    } else if s.contains("device offline") || (s.contains("device '") && s.contains("not found")) || s.contains("no devices/emulators") || s.contains("error: closed") {
        Some(Error::Offline)
    } else {
        None
    }
}

fn explain_connect(serial: &str, text: &str) -> Error {
    let lower = text.to_lowercase();
    if lower.contains("authenticate") {
        Error::Unauthorized
    } else if lower.contains("refused") || lower.contains("10061") {
        Error::msg(format!("{serial} is on the network but refuses ADB. Turn on USB debugging (or Network debugging) in the TV's Developer options."))
    } else if lower.contains("timed out") || lower.contains("10060") || lower.contains("no route") || lower.contains("10065") || lower.contains("failed to respond") {
        Error::msg(format!("Nothing answered at {serial}. Check that the TV is on, and that its IP address has not changed."))
    } else {
        Error::msg(format!("Could not connect to {serial}: {text}"))
    }
}

pub fn normalize_address(address: &str) -> Result<String> {
    let address = address.trim().trim_start_matches("tcp://");
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().map_err(|_| Error::msg(format!("\"{port}\" is not a port number.")))?),
        None => (address, DEFAULT_PORT),
    };
    let valid = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
    if host.is_empty() || host.starts_with('-') || !host.bytes().all(valid) {
        return Err(Error::msg("Enter the TV's IP address, for example 192.168.1.20."));
    }
    Ok(format!("{host}:{port}"))
}

fn parse_devices(text: &str) -> Vec<Attached> {
    text.lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?.to_string();
            let state = match parts.next()? {
                "no" => "no permissions".to_string(),
                state => state.to_string(),
            };
            let model = parts.find_map(|p| p.strip_prefix("model:")).unwrap_or("").replace('_', " ");
            Some(Attached { serial, state, model })
        })
        .collect()
}

/// Splits a typed command like a shell does, but leaves the backslashes of Windows paths alone.
pub fn split_args(line: &str) -> Result<Vec<String>> {
    let mut args = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted: Option<char> = None;
    for c in line.chars() {
        match quoted {
            Some(q) if c == q => quoted = None,
            Some(_) => current.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                quoted = Some(c);
                current.get_or_insert_default();
            }
            None if c.is_whitespace() => args.extend(current.take()),
            None => current.get_or_insert_default().push(c),
        }
    }
    if quoted.is_some() {
        return Err(Error::msg("A quotation mark is missing."));
    }
    args.extend(current);
    Ok(args)
}

pub fn exe_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// A command that does not flash a console window on Windows, and runs as if it was started
/// outside our AppImage on Linux.
pub fn quiet(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "linux")]
    if let Some(root) = std::env::var_os("APPDIR") {
        leave_appimage(&mut command, Path::new(&root), std::env::vars_os());
    }
    command
}

/// An AppImage points library and theme paths at its own copies, which breaks the computer's own
/// programs. It also starts in its own folder, and a program left running there (the adb server)
/// would keep the image mounted.
#[cfg(target_os = "linux")]
fn leave_appimage(
    command: &mut Command,
    root: &Path,
    vars: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) {
    for (key, value) in vars {
        if ["APPDIR", "APPIMAGE", "ARGV0", "OWD", "GTK_THEME"].iter().any(|k| key == *k) {
            command.env_remove(&key);
            continue;
        }
        let (own, others): (Vec<_>, Vec<_>) = std::env::split_paths(&value).partition(|p| p.starts_with(root));
        if own.is_empty() {
            continue;
        }
        let others = others.into_iter().filter(|p| !p.as_os_str().is_empty());
        match std::env::join_paths(others) {
            Ok(rest) if !rest.is_empty() => command.env(&key, rest),
            _ => command.env_remove(&key),
        };
    }
    command.current_dir(std::env::var_os("HOME").filter(|h| Path::new(h).is_dir()).unwrap_or_else(|| "/".into()));
}

/// Starts a program that lives on by itself.
pub fn launch(mut command: Command) -> std::io::Result<()> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    // Unix keeps a finished program as a zombie until someone asks for its result.
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn run(command: Command, timeout: Duration, report: &dyn Report) -> Result<Output> {
    run_with(command, timeout, Duration::ZERO, report)
}

/// Like [`run`], but asks the program to close and gives it `grace` to finish before it is ended.
pub fn run_with(mut command: Command, timeout: Duration, grace: Duration, report: &dyn Report) -> Result<Output> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Error::AdbMissing } else { e.into() })?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = Instant::now();
    let mut pause = Duration::from_millis(2);
    let mut asked: Option<Instant> = None;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let stop = if report.cancelled() {
            Some(Error::Cancelled)
        } else if started.elapsed() > timeout {
            Some(Error::Timeout)
        } else {
            None
        };
        if let Some(error) = stop {
            if !grace.is_zero() && asked.is_none() {
                ask_to_close(child.id());
            }
            if asked.get_or_insert_with(Instant::now).elapsed() >= grace {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    };
    Ok(Output {
        code: status.code().unwrap_or(-1),
        stdout: finish(&stdout),
        stderr: String::from_utf8_lossy(&finish(&stderr)).into_owned(),
    })
}

fn ask_to_close(pid: u32) {
    let pid = pid.to_string();
    let (program, args) = if cfg!(windows) { ("taskkill", ["/PID", &pid]) } else { ("kill", ["-INT", &pid]) };
    let _ = quiet(Path::new(program)).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

type Pipe = std::sync::mpsc::Receiver<Vec<u8>>;

fn drain(stream: Option<impl Read + Send + 'static>) -> Pipe {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Some(mut stream) = stream else { return };
        let mut chunk = vec![0; 64 * 1024];
        while let Ok(n) = stream.read(&mut chunk) {
            if n == 0 || send.send(chunk[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    receive
}

/// The first adb command starts the adb server, which inherits our pipes and never closes them,
/// so waiting for end-of-file would hang. The gap limit ends the read once the child has exited.
fn finish(pipe: &Pipe) -> Vec<u8> {
    let mut all = Vec::new();
    while let Ok(chunk) = pipe.recv_timeout(Duration::from_millis(500)) {
        all.extend(chunk);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_survives_shell_metacharacters() {
        assert_eq!(quote("com.example.app"), "com.example.app");
        assert_eq!(quote("two words"), "'two words'");
        assert_eq!(quote("it's; rm -rf /"), r"'it'\''s; rm -rf /'");
        assert_eq!(quote("$(reboot)"), "'$(reboot)'");
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn addresses() {
        assert_eq!(normalize_address(" 192.168.1.150 ").unwrap(), "192.168.1.150:5555");
        assert_eq!(normalize_address("10.0.0.2:37001").unwrap(), "10.0.0.2:37001");
        assert_eq!(normalize_address("tcp://0.tcp.eu.ngrok.io:12345").unwrap(), "0.tcp.eu.ngrok.io:12345");
        assert!(normalize_address("").is_err());
        assert!(normalize_address("-s evil").is_err());
        assert!(normalize_address("10.0.0.2:http").is_err());
    }

    #[test]
    fn device_list() {
        let text = "* daemon started successfully\nList of devices attached\n192.168.1.150:5555    device product:x model:Example_TV_Box device:y transport_id:1\nABC unauthorized usb:1-1\nDEF no permissions (missing udev rules?); see [http://developer.android.com/tools/device.html] usb:1-2\n\n";
        let list = parse_devices(text);
        assert_eq!(list.len(), 3);
        assert_eq!(list[2].state, "no permissions");
        assert_eq!(list[0].model, "Example TV Box");
        assert_eq!(list[1].state, "unauthorized");
    }

    #[test]
    fn links() {
        assert_eq!(Link::of("G070VM1234"), Link::Usb);
        assert_eq!(Link::of("192.168.1.20:5555"), Link::Network);
        assert_eq!(Link::of("adb-G070VM1234-a1b2c3._adb-tls-connect._tcp"), Link::Network);
        assert_eq!(Link::of("emulator-5554"), Link::Emulator);
    }

    #[test]
    fn typed_commands() {
        assert_eq!(split_args(r#"install -r "C:\My apps\a.apk""#).unwrap(), ["install", "-r", r"C:\My apps\a.apk"]);
        assert_eq!(split_args("  push a ''  ").unwrap(), ["push", "a", ""]);
        assert!(split_args("push \"a").is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn programs_do_not_inherit_the_appimage() {
        let vars = [
            ("APPDIR", "/tmp/.mount_x"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_x/usr/lib:/tmp/.mount_x/usr/lib64:"),
            ("PATH", "/tmp/.mount_x/usr/bin:/usr/local/bin:/usr/bin"),
            ("XDG_DATA_DIRS", "/tmp/.mount_x/usr/share:/usr/share"),
            ("GTK_THEME", "Adwaita:light"),
            ("LANG", "en_GB.UTF-8"),
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
        ];
        let mut command = Command::new("true");
        leave_appimage(&mut command, Path::new("/tmp/.mount_x"), vars.iter().map(|(k, v)| (k.into(), v.into())));
        let mut changes: Vec<_> =
            command.get_envs().map(|(k, v)| (k.to_str().unwrap(), v.map(|v| v.to_str().unwrap()))).collect();
        changes.sort();
        assert_eq!(
            changes,
            [
                ("APPDIR", None),
                ("GTK_THEME", None),
                ("LD_LIBRARY_PATH", None),
                ("PATH", Some("/usr/local/bin:/usr/bin")),
                ("XDG_DATA_DIRS", Some("/usr/share")),
            ]
        );
        assert!(command.get_current_dir().is_some());
    }

    fn out(code: i32, text: &str) -> Output {
        Output { code, stdout: text.as_bytes().to_vec(), stderr: String::new() }
    }

    #[test]
    fn refusals_are_errors_even_with_exit_code_zero() {
        assert!(checked(out(0, "Failure [not installed for 0]")).is_err());
        assert!(checked(out(0, "Success\n")).is_ok());
        let error = checked(out(255, "\nException occurred while executing 'disable-user':\njava.lang.IllegalArgumentException: Unknown package: com.nope\n\tat x")).unwrap_err();
        assert!(error.to_string().contains("Unknown package: com.nope"), "{error}");
    }
}