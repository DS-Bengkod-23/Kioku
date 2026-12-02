import KiokuMark from "./KiokuMark";
import { cn } from "@/lib/utils";

interface Props {
  // sm: header aplikasi & halaman publik, md: header besar / footer.
  size?: "sm" | "md";
  // "dark" untuk latar gelap (mis. footer tinta).
  theme?: "light" | "dark";
  className?: string;
  // Sembunyikan tulisan "Kioku" (mis. sidebar sempit).
  markOnly?: boolean;
}

// Logo Kioku yang dipakai di seluruh aplikasi: Kioku Mark + wordmark.
export default function KiokuLogo({ size = "sm", theme = "light", className, markOnly = false }: Props) {
  const markSize = size === "md" ? 36 : 30;
  return (
    <span className={cn("inline-flex items-center gap-2", className)}>
      <KiokuMark
        size={markSize}
        tone={theme === "dark" ? "light" : "color"}
        idPrefix={`logo-${size}-${theme}`}
        title="Kioku"
      />
      {!markOnly && (
        <span
          className={cn(
            "font-display font-bold tracking-tight",
            size === "md" ? "text-xl" : "text-lg",
            theme === "dark" ? "text-white" : "text-brand-900"
          )}
        >
          Kioku
        </span>
      )}
    </span>
  );
}
