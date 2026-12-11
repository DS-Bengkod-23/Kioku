import { clsx, type ClassValue } from "clsx"
import { twMerge } from "tailwind-merge"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

export function isDateOverdue(dueDate: string): boolean {
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  // Re-anchor ke local midnight (sama seperti daysUntil() di bawah) — tanggal-only
  // string ("2026-07-16") di-parse sebagai UTC midnight oleh spec ECMAScript, jadi
  // tanpa ini, task yang due "hari ini" bisa salah dianggap overdue di timezone
  // dengan offset negatif terhadap UTC.
  const due = new Date(dueDate);
  due.setHours(0, 0, 0, 0);
  return due < today;
}

// Jumlah hari kalender (bisa negatif kalau sudah lewat) sampai dueDate, dihitung
// dari local midnight ke local midnight — supaya konsisten dengan isDateOverdue()
// dan tidak sensitif terhadap jam-saat-ini/timezone seperti perhitungan mentah
// `(new Date(dueDate) - Date.now()) / 86400000`.
export function daysUntil(dueDate: string): number {
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const due = new Date(dueDate);
  due.setHours(0, 0, 0, 0);
  return Math.round((due.getTime() - today.getTime()) / 86400000);
}

// localStorage bisa berisi JSON korup (mis. literal string "undefined" dari
// JSON.stringify(undefined)) — parse selalu lewat helper ini supaya tidak ada
// JSON.parse mentah yang bisa meng-crash render.
export function readUserProfile(): { email?: string; name?: string; [key: string]: unknown } {
  if (typeof window === "undefined") return {};
  const raw = localStorage.getItem("user_profile");
  if (!raw) return {};
  try {
    return JSON.parse(raw);
  } catch {
    localStorage.removeItem("user_profile");
    return {};
  }
}

interface ApiErrorShape {
  response?: {
    status?: unknown;
    data?: {
      detail?: unknown;
    };
  };
}

export function formatLocalDateTimeInput(isoString?: string | null): string {
  if (!isoString) return "";
  const d = new Date(isoString);
  if (Number.isNaN(d.getTime())) return "";
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  const hours = String(d.getHours()).padStart(2, "0");
  const minutes = String(d.getMinutes()).padStart(2, "0");
  return `${year}-${month}-${day}T${hours}:${minutes}`;
}

export function getApiErrorStatus(err: unknown): number | undefined {
  if (typeof err !== "object" || err === null) return undefined;
  const status = (err as ApiErrorShape).response?.status;
  return typeof status === "number" ? status : undefined;
}

export function extractApiError(err: unknown, fallback: string): string {
  if (typeof err !== "object" || err === null) return fallback;
  const detail = (err as ApiErrorShape).response?.data?.detail;
  if (!detail) return fallback;
  if (typeof detail === "string") return detail;
  if (Array.isArray(detail)) {
    return detail
      .map((item) => {
        if (typeof item === "object" && item !== null && "msg" in item) {
          const msg = (item as { msg?: unknown }).msg;
          if (msg !== undefined && msg !== null) return String(msg);
        }
        return String(item);
      })
      .join(" · ");
  }
  return fallback;
}
