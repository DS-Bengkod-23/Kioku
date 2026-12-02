// Mengambil sumber audio (mikrofon, audio tab) dan menggabungkannya menjadi satu
// aliran di browser, supaya server cukup menerima satu rekaman.

export class MicPermissionError extends Error {
  constructor() {
    super(
      "Izin mikrofon ditolak. Klik ikon gembok di samping alamat situs, izinkan mikrofon, lalu coba lagi."
    );
    this.name = "MicPermissionError";
  }
}

export class MicUnavailableError extends Error {
  constructor() {
    super("Mikrofon tidak ditemukan atau sedang dipakai aplikasi lain.");
    this.name = "MicUnavailableError";
  }
}

// User membatalkan dialog berbagi tab.
export class TabShareCancelledError extends Error {
  constructor() {
    super("Berbagi tab dibatalkan.");
    this.name = "TabShareCancelledError";
  }
}

// User berbagi tab tapi tidak mencentang "Bagikan audio tab".
export class TabAudioMissingError extends Error {
  constructor() {
    super(
      "Audio tab tidak ikut dibagikan, jadi suara peserta lain tidak akan terekam. Pilih tab rapat dan centang \"Bagikan audio tab\"."
    );
    this.name = "TabAudioMissingError";
  }
}

export async function getMicStream(): Promise<MediaStream> {
  try {
    return await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
    });
  } catch (err) {
    const name = (err as DOMException)?.name;
    if (name === "NotAllowedError" || name === "SecurityError") throw new MicPermissionError();
    if (name === "NotFoundError" || name === "NotReadableError" || name === "OverconstrainedError") {
      throw new MicUnavailableError();
    }
    throw err;
  }
}

// Video wajib diminta di Chrome agar dialog berbagi tab muncul; track video-nya
// dibiarkan hidup (bukan di-stop) karena di sebagian versi Chrome menghentikan
// track video ikut mengakhiri berbagi tab. Video tidak pernah direkam.
export async function getTabStream(): Promise<MediaStream> {
  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getDisplayMedia({
      video: true,
      audio: true,
      // Petunjuk untuk Chrome: utamakan pilihan tab dan tampilkan opsi audio tab.
      preferCurrentTab: false,
      selfBrowserSurface: "exclude",
      systemAudio: "include",
    } as DisplayMediaStreamOptions);
  } catch (err) {
    const name = (err as DOMException)?.name;
    if (name === "NotAllowedError" || name === "AbortError") throw new TabShareCancelledError();
    throw err;
  }
  if (stream.getAudioTracks().length === 0) {
    stream.getTracks().forEach((t) => t.stop());
    throw new TabAudioMissingError();
  }
  return stream;
}

export interface MixedAudio {
  stream: MediaStream;
  close: () => void;
}

// Menggabungkan mikrofon (+ audio tab bila ada) lewat Web Audio. Kalau berbagi tab
// berhenti di tengah, node-nya hanya berhenti mengirim suara; aliran hasil tetap
// hidup sehingga rekaman mikrofon jalan terus.
export function mixStreams(mic: MediaStream, tab?: MediaStream | null): MixedAudio {
  if (!tab) {
    return { stream: mic, close: () => {} };
  }
  const AudioCtx =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  const ctx = new AudioCtx();
  const destination = ctx.createMediaStreamDestination();
  ctx.createMediaStreamSource(mic).connect(destination);
  ctx.createMediaStreamSource(new MediaStream(tab.getAudioTracks())).connect(destination);
  return {
    stream: destination.stream,
    close: () => {
      ctx.close().catch(() => {});
    },
  };
}

export function stopStream(stream: MediaStream | null | undefined) {
  stream?.getTracks().forEach((t) => t.stop());
}
