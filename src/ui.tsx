import { Dialog } from "@base-ui/react/dialog";
import { Menu as BaseMenu } from "@base-ui/react/menu";
import { Select as BaseSelect } from "@base-ui/react/select";
import { Switch as BaseSwitch } from "@base-ui/react/switch";
import { CaretDown, Check, CircleNotch, DotsThree, MagnifyingGlass, WarningCircle, X, type Icon } from "@phosphor-icons/react";
import type { ButtonHTMLAttributes, InputHTMLAttributes, ReactNode } from "react";
import { api } from "./lib/api";
import { errorText, showError } from "./lib/state";

export const cx = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(" ");

const KINDS = {
  primary: "bg-blue text-on-accent hover:brightness-110",
  plain: "bg-raised text-text hover:bg-hover",
  danger: "bg-raised text-red hover:bg-red hover:text-on-accent",
  quiet: "text-muted hover:bg-raised hover:text-text",
};

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  kind?: keyof typeof KINDS;
  icon?: Icon;
  busy?: boolean;
}

export function Button({ kind = "plain", icon: I, busy, className, children, disabled, ...rest }: ButtonProps) {
  return (
    <button
      type="button"
      disabled={disabled || busy}
      className={cx(
        "inline-flex h-8 shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-md font-medium transition-colors disabled:opacity-45 disabled:pointer-events-none",
        children ? "px-3" : "w-8",
        KINDS[kind],
        className,
      )}
      {...rest}
    >
      {busy ? <CircleNotch size={16} className="animate-spin" /> : I && <I size={16} />}
      {children}
    </button>
  );
}

export function Input({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      spellCheck={false}
      autoComplete="off"
      className={cx("h-8 min-w-0 rounded-md border border-line bg-canvas px-2.5 placeholder:text-muted/80", className)}
      {...rest}
    />
  );
}

export function SearchInput(props: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <div className={cx("relative", props.className)}>
      <MagnifyingGlass size={15} className="pointer-events-none absolute left-2.5 top-2 text-muted" />
      <Input {...props} className="w-full pl-8" />
    </div>
  );
}

export function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange: (on: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <BaseSwitch.Root
      checked={checked}
      onCheckedChange={onChange}
      disabled={disabled}
      aria-label={label}
      className="flex h-5 w-9 shrink-0 items-center rounded-full bg-hover transition-colors data-checked:bg-green disabled:opacity-45"
    >
      <BaseSwitch.Thumb className="block size-4 translate-x-0.5 rounded-full bg-white transition-transform data-checked:translate-x-[18px]" />
    </BaseSwitch.Root>
  );
}

export function Checkbox({ checked, onChange, label }: { checked: boolean; onChange: (on: boolean) => void; label: string }) {
  return (
    <input
      type="checkbox"
      aria-label={label}
      checked={checked}
      onChange={(e) => onChange(e.target.checked)}
      onClick={(e) => e.stopPropagation()}
      className="check"
    />
  );
}

export interface Option {
  value: string;
  label: string;
}

export function Select({ value, options, onChange, label, className }: { value: string; options: Option[]; onChange: (value: string) => void; label: string; className?: string }) {
  return (
    <BaseSelect.Root value={value} onValueChange={(v) => v !== null && v !== value && onChange(v)} items={options}>
      <BaseSelect.Trigger
        aria-label={label}
        className={cx("flex h-8 items-center justify-between gap-2 rounded-md bg-raised px-2.5 hover:bg-hover", className)}
      >
        <BaseSelect.Value className="truncate" />
        <CaretDown size={13} className="shrink-0 text-muted" />
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner sideOffset={4} alignItemWithTrigger={false} className="z-50">
          <BaseSelect.Popup className="max-h-80 min-w-(--anchor-width) overflow-y-auto rounded-lg border border-line bg-panel p-1 shadow-xl shadow-black/30">
            {options.map((o) => (
              <BaseSelect.Item key={o.value} value={o.value} className="flex h-8 items-center gap-2 rounded px-2 outline-none data-highlighted:bg-raised">
                <span className="w-4">
                  <BaseSelect.ItemIndicator>
                    <Check size={14} className="text-blue" />
                  </BaseSelect.ItemIndicator>
                </span>
                <BaseSelect.ItemText>{o.label}</BaseSelect.ItemText>
              </BaseSelect.Item>
            ))}
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}

export interface MenuItem {
  label: string;
  icon?: Icon;
  danger?: boolean;
  run: () => void;
}

export function Menu({ items, label, children }: { items: MenuItem[]; label: string; children?: ReactNode }) {
  return (
    <BaseMenu.Root>
      <BaseMenu.Trigger
        aria-label={label}
        onClick={(e) => e.stopPropagation()}
        className={cx(
          "inline-flex h-8 shrink-0 items-center justify-center gap-1.5 rounded-md font-medium",
          children ? "bg-raised px-3 hover:bg-hover" : "w-8 text-muted hover:bg-raised hover:text-text data-popup-open:bg-raised",
        )}
      >
        {children ?? <DotsThree size={20} weight="bold" />}
      </BaseMenu.Trigger>
      <BaseMenu.Portal>
        <BaseMenu.Positioner sideOffset={4} align="end" className="z-50">
          <BaseMenu.Popup className="min-w-44 rounded-lg border border-line bg-panel p-1 shadow-xl shadow-black/30 outline-none">
            {items.map(({ label, icon: I, danger, run }) => (
              <BaseMenu.Item
                key={label}
                onClick={(e) => {
                  e.stopPropagation();
                  run();
                }}
                className={cx("flex h-8 items-center gap-2.5 rounded px-2.5 outline-none data-highlighted:bg-raised", danger && "text-red")}
              >
                {I && <I size={16} />}
                {label}
              </BaseMenu.Item>
            ))}
          </BaseMenu.Popup>
        </BaseMenu.Positioner>
      </BaseMenu.Portal>
    </BaseMenu.Root>
  );
}

export function Modal({ title, onClose, children, wide }: { title: ReactNode; onClose: () => void; children: ReactNode; wide?: boolean }) {
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-40 bg-black/55" />
        <Dialog.Popup
          className={cx(
            "fixed left-1/2 top-1/2 z-40 flex max-h-[86vh] -translate-x-1/2 -translate-y-1/2 flex-col rounded-xl border border-line bg-panel shadow-2xl shadow-black/40 outline-none",
            wide ? "w-[680px]" : "w-[440px]",
          )}
        >
          <div className="flex items-start justify-between gap-4 px-5 pt-4">
            <Dialog.Title className="pt-1 text-base font-semibold">{title}</Dialog.Title>
            <Dialog.Close aria-label="Close" className="inline-flex size-8 items-center justify-center rounded-md text-muted hover:bg-raised hover:text-text">
              <X size={16} />
            </Dialog.Close>
          </div>
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** A page: its name, the actions that belong to it, and the scrolling part. */
export function PageFrame({ title, about, actions, bar, children }: { title: string; about?: ReactNode; actions?: ReactNode; bar?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="px-7 pb-3 pt-6">
        <div className="flex items-start justify-between gap-6">
          <div className="min-w-0">
            <h1 className="text-[22px] font-semibold leading-8 tracking-[-0.01em]">{title}</h1>
            {about && <p className="mt-0.5 max-w-[68ch] leading-5 text-muted">{about}</p>}
          </div>
          {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
        </div>
        {bar && <div className="mt-4 flex items-center gap-2">{bar}</div>}
      </header>
      {/* pt-1 leaves room for the focus outline of whatever comes first. */}
      <div className="min-h-0 flex-1 overflow-y-auto px-7 pb-7 pt-1">{children}</div>
    </div>
  );
}

export function Section({ title, children, aside }: { title: string; children: ReactNode; aside?: ReactNode }) {
  return (
    <section className="mb-7">
      <div className="mb-1.5 flex min-h-8 items-center justify-between">
        <h2 className="font-semibold">{title}</h2>
        {aside}
      </div>
      {children}
    </section>
  );
}

/** Rows that belong together share one panel, separated by lines. */
export function Rows({ children }: { children: ReactNode }) {
  return <div className="divide-y divide-line overflow-hidden rounded-lg bg-panel">{children}</div>;
}

export function Row({ title, help, children, below }: { title: ReactNode; help?: ReactNode; children?: ReactNode; below?: ReactNode }) {
  return (
    <div className="px-4 py-3">
      <div className="flex items-center justify-between gap-6">
        <div className="min-w-0">
          <div className="font-medium">{title}</div>
          {help && <div className="mt-0.5 max-w-[62ch] leading-5 text-muted">{help}</div>}
        </div>
        {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
      </div>
      {below}
    </div>
  );
}

export function Notice({ tone = "yellow", children, action }: { tone?: "yellow" | "red" | "blue"; children: ReactNode; action?: ReactNode }) {
  const color = { yellow: "text-yellow", red: "text-red", blue: "text-blue" }[tone];
  return (
    <div role="status" className="mb-4 flex items-center gap-3 rounded-lg bg-panel px-4 py-3">
      <WarningCircle size={20} weight="fill" className={cx("shrink-0", color)} />
      <div className="selectable min-w-0 flex-1 leading-5">{children}</div>
      {action}
    </div>
  );
}

export function Empty({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-col items-center gap-3 px-6 py-16 text-center">
      <div className="text-base font-semibold">{title}</div>
      {children && <div className="max-w-[48ch] leading-5 text-muted">{children}</div>}
      {action}
    </div>
  );
}

export function Loading({ what }: { what: string }) {
  return (
    <div className="flex items-center justify-center gap-2.5 py-16 text-muted">
      <CircleNotch size={18} className="animate-spin" />
      {what}
    </div>
  );
}

export function Failed({ error, retry }: { error: unknown; retry: () => void }) {
  return (
    <Empty title="That did not work" action={<Button onClick={retry}>Try again</Button>}>
      <span className="selectable">{errorText(error)}</span>
    </Empty>
  );
}

export function Segments<T extends string>({ value, options, onChange, label }: { value: T; options: { value: T; label: string; count?: number }[]; onChange: (value: T) => void; label: string }) {
  return (
    <div role="radiogroup" aria-label={label} className="flex rounded-md bg-panel p-0.5">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          onClick={() => onChange(o.value)}
          className={cx("h-7 whitespace-nowrap rounded px-2.5 font-medium", o.value === value ? "bg-hover text-text" : "text-muted hover:text-text")}
        >
          {o.label}
          {o.count !== undefined && <span className="ml-1.5 font-normal tabular-nums text-muted">{o.count}</span>}
        </button>
      ))}
    </div>
  );
}

export function WebLink({ href, children, className }: { href: string; children: ReactNode; className?: string }) {
  return (
    <a
      href={href}
      title={href}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        api.openWeb(href).catch(showError);
      }}
      className={cx("text-blue underline-offset-2 hover:underline", className)}
    >
      {children}
    </a>
  );
}
