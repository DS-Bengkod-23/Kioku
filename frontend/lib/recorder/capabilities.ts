// Deteksi dukungan browser untuk rekam langsung. Semua fungsi aman dipanggil saat
// SSR (mengembalikan false/null kalau `window` tidak ada).

// Urutan preferensi tipe rekaman. Backend hanya menerima base MIME audio/webm,
// audio/mp4, dan audio/ogg (parameter codec dibuang di server).
// Chrome/Edge -> WebM, Safari -> MP4, Firefox -> Ogg/WebM.
const MIME_CANDIDATES = [
  "audio/webm;codecs=opus",
  "audio/webm",
  "audio/mp4",
  "audio/ogg;codecs=opus",
  "audio/ogg",
];

export function pickMimeType(): string | null {
  if (typeof window === "undefined" || typeof MediaRecorder === "undefined") return null;
  // isTypeSupported tidak ada di Safari lama — anggap tidak bisa merekam.
  if (typeof MediaRecorder.isTypeSupported !== "function") return null;
  return MIME_CANDIDATES.find((type) => MediaRecorder.isTypeSupported(type)) ?? null;
}

export function canRecord(): boolean {
  if (typeof window === "undefined" || typeof navigator === "undefined") return false;
  if (!navigator.mediaDevices?.getUserMedia) return false;
  return pickMimeType() !== null;
}

function isMobile(): boolean {
  const uaData = (navigator as Navigator & { userAgentData?: { mobile?: boolean } }).userAgentData;
  if (uaData && typeof uaData.mobile === "boolean") return uaData.mobile;
  return /Android|iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent);
}

// Audio tab lewat getDisplayMedia hanya bisa di Chrome & Edge desktop. Firefox dan
// Safari punya getDisplayMedia tapi tidak menyertakan audio tab; di HP tidak ada
// sama sekali. Deteksi fitur saja tidak cukup, jadi dicek lewat user agent.
export function canCaptureTabAudio(): boolean {
  if (!canRecord()) return false;
  if (!navigator.mediaDevices?.getDisplayMedia) return false;
  if (isMobile()) return false;
  const ua = navigator.userAgent;
  if (/Firefox|FxiOS/i.test(ua)) return false;
  const isChromium = /Chrome\/|Chromium\/|Edg\//.test(ua);
  return isChromium;
}

export function isMobileDevice(): boolean {
  if (typeof navigator === "undefined") return false;
  return isMobile();
}

export function supportsWakeLock(): boolean {
  return typeof navigator !== "undefined" && "wakeLock" in navigator;
}
