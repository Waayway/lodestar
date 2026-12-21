import type { ComponentChildren } from "preact";
import type { Icon } from "@/icons";
import { cn } from "@/lib/cn";

/**
 * A part of the page under a small, quiet heading (sentence case, no tracking — Rail's
 * `section.block h2`, not Control Room's uppercase instrument label).
 */
export function Section({
  title,
  icon: Glyph,
  label,
  actions,
  className,
  children,
}: {
  title: ComponentChildren;
  icon?: Icon;
  /** The section's accessible name when `title` is not plain text. */
  label?: string;
  /** A control for the section, at the right end of the heading row (after the rule). */
  actions?: ComponentChildren;
  className?: string;
  children: ComponentChildren;
}) {
  return (
    <section aria-label={label} className={cn("min-w-0", className)}>
      <div className="mb-2.5 flex items-center gap-2">
        <SectionHeading icon={Glyph} className="mb-0 min-w-0 flex-1">
          {title}
        </SectionHeading>
        {actions}
      </div>
      {children}
    </section>
  );
}

export function SectionHeading({
  icon: Glyph,
  className,
  children,
}: {
  icon?: Icon;
  className?: string;
  children: ComponentChildren;
}) {
  return (
    <h2
      className={cn(
        "font-sans text-muted mt-0 mb-2.5 flex items-center gap-2 text-[12px] font-semibold normal-case",
        "after:border-line after:ml-1.5 after:flex-1 after:border-t after:content-['']",
        className,
      )}
    >
      {Glyph && <Glyph aria-hidden="true" className="size-4" />}
      {children}
    </h2>
  );
}
