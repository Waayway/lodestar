import { Toaster as Sonner, type ToasterProps } from "sonner"
import {
  ToastError,
  ToastInfo,
  ToastSuccess,
  ToastWarning,
  Building,
} from "@/icons"

/** Toasts in the console's panel colours. Always `light`: the one palette's panel is white in
 * both themes, and Sonner's dark text is unreadable on it. */
const Toaster = ({ ...props }: ToasterProps) => {
  return (
    <Sonner
      theme="light"
      className="toaster group"
      icons={{
        success: <ToastSuccess className="text-ok size-4" />,
        info: <ToastInfo className="text-info size-4" />,
        warning: <ToastWarning className="text-warn size-4" />,
        error: <ToastError className="text-bad size-4" />,
        loading: <Building className="size-4 animate-spin" />,
      }}
      style={
        {
          "--normal-bg": "var(--panel)",
          "--normal-text": "var(--fg)",
          "--normal-border": "var(--line)",
          "--border-radius": "var(--r)",
          fontFamily: "var(--font)",
        } as React.CSSProperties
      }
      {...props}
    />
  )
}

export { Toaster }
