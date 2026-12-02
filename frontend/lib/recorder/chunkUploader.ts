// Antrean pengiriman potongan audio, berurutan satu per satu, di memori.
//
// - Potongan dikirim sesuai urutan indeks; potongan berikutnya baru dikirim setelah
//   yang sebelumnya terkonfirmasi, jadi potongan yang sudah sampai selalu berupa
//   deret 0..n-1 tanpa celah.
// - Gagal karena jaringan / 5xx / 429 → dicoba ulang dengan jeda bertambah
//   (1s, 2s, 4s, ... maks 30s). Begitu browser kembali online, jeda dipotong.
// - 413 (batas ukuran/durasi) → antrean berhenti dengan alasan "limit".
// - 4xx lain (sesi tidak lagi menerima potongan, bukan organizer, dll) → "fatal".
// - Blob tetap disimpan sampai pemanggil memanggil dispose(), supaya indeks yang
//   dilaporkan hilang oleh backend saat finish bisa dikirim ulang.

export type UploadFn = (index: number, chunk: Blob, signal: AbortSignal) => Promise<unknown>;

export type HaltReason = "limit" | "fatal";

export interface UploaderState {
  confirmedCount: number;
  pendingCount: number;
  retrying: boolean;
  halted: HaltReason | null;
  lastError: unknown;
}

export class UploadHaltedError extends Error {
  constructor(public reason: HaltReason, public cause: unknown) {
    super(reason === "limit" ? "Batas rekaman tercapai." : "Pengiriman potongan dihentikan.");
    this.name = "UploadHaltedError";
  }
}

const BASE_DELAY_MS = 1000;
const MAX_DELAY_MS = 30000;

function httpStatus(err: unknown): number | undefined {
  return (err as { response?: { status?: number } })?.response?.status;
}

function isRetryable(err: unknown): boolean {
  const status = httpStatus(err);
  if (status === undefined) {
    // Tidak ada respons: jaringan putus, timeout, CORS saat server mati, dll.
    // Kecuali kalau memang dibatalkan oleh dispose().
    return (err as { name?: string; code?: string })?.code !== "ERR_CANCELED";
  }
  return status >= 500 || status === 408 || status === 429;
}

export class ChunkUploader {
  private chunks = new Map<number, Blob>();
  private confirmed = new Set<number>();
  private queue: number[] = [];
  private running = false;
  private retrying = false;
  private halted: HaltReason | null = null;
  private haltError: unknown = null;
  private lastError: unknown = null;
  private disposed = false;
  private abort = new AbortController();
  private wakeSleep: (() => void) | null = null;
  private drainWaiters: { resolve: () => void; reject: (e: unknown) => void }[] = [];

  constructor(
    private upload: UploadFn,
    private onChange: (state: UploaderState) => void
  ) {
    if (typeof window !== "undefined") {
      window.addEventListener("online", this.handleOnline);
    }
  }

  private handleOnline = () => {
    this.wakeSleep?.();
  };

  getState(): UploaderState {
    return {
      confirmedCount: this.confirmed.size,
      pendingCount: this.queue.length,
      retrying: this.retrying,
      halted: this.halted,
      lastError: this.lastError,
    };
  }

  // Jumlah potongan berurutan dari indeks 0 yang sudah terkonfirmasi.
  contiguousConfirmed(): number {
    let n = 0;
    while (this.confirmed.has(n)) n++;
    return n;
  }

  totalEnqueued(): number {
    return this.chunks.size;
  }

  enqueue(index: number, chunk: Blob) {
    if (this.disposed || this.halted) return;
    this.chunks.set(index, chunk);
    this.queue.push(index);
    this.emit();
    void this.run();
  }

  // Kirim ulang indeks yang dilaporkan hilang oleh backend. Mengembalikan false
  // kalau ada indeks yang blob-nya tidak kita punya (tidak bisa dikirim ulang).
  resend(indices: number[]): boolean {
    if (this.disposed) return false;
    const unknown = indices.filter((i) => !this.chunks.has(i));
    if (unknown.length > 0) return false;
    for (const i of [...indices].sort((a, b) => a - b)) {
      this.confirmed.delete(i);
      if (!this.queue.includes(i)) this.queue.push(i);
    }
    this.queue.sort((a, b) => a - b);
    this.halted = null;
    this.haltError = null;
    this.emit();
    void this.run();
    return true;
  }

  // Buang potongan yang belum terkonfirmasi (dipakai setelah 413: rekaman dipotong
  // sampai bagian terakhir yang diterima backend).
  dropPending() {
    for (const i of this.queue) this.chunks.delete(i);
    this.queue = [];
    this.emit();
  }

  // Selesai ketika antrean kosong. Ditolak dengan UploadHaltedError kalau antrean
  // berhenti karena 413 atau error fatal.
  drain(): Promise<void> {
    if (this.halted) return Promise.reject(new UploadHaltedError(this.halted, this.haltError));
    if (this.queue.length === 0 && !this.running) return Promise.resolve();
    return new Promise((resolve, reject) => {
      this.drainWaiters.push({ resolve, reject });
    });
  }

  dispose() {
    this.disposed = true;
    this.abort.abort();
    this.wakeSleep?.();
    this.chunks.clear();
    this.queue = [];
    if (typeof window !== "undefined") {
      window.removeEventListener("online", this.handleOnline);
    }
    const waiters = this.drainWaiters;
    this.drainWaiters = [];
    waiters.forEach((w) => w.reject(new UploadHaltedError("fatal", new Error("disposed"))));
  }

  private emit() {
    if (!this.disposed) this.onChange(this.getState());
  }

  private settleDrain() {
    if (this.queue.length > 0) return;
    const waiters = this.drainWaiters;
    this.drainWaiters = [];
    if (this.halted) {
      const err = new UploadHaltedError(this.halted, this.haltError);
      waiters.forEach((w) => w.reject(err));
    } else {
      waiters.forEach((w) => w.resolve());
    }
  }

  private sleep(ms: number): Promise<void> {
    return new Promise((resolve) => {
      // `timer` dipakai di dalam `done` hanya saat dipanggil (setelah baris berikutnya),
      // jadi aman dideklarasikan sesudah `done`.
      const done = () => {
        clearTimeout(timer);
        this.wakeSleep = null;
        resolve();
      };
      const timer = setTimeout(done, ms);
      this.wakeSleep = done;
    });
  }

  private async run() {
    if (this.running) return;
    this.running = true;
    let attempt = 0;
    try {
      while (this.queue.length > 0 && !this.disposed && !this.halted) {
        const index = this.queue[0];
        const chunk = this.chunks.get(index);
        if (!chunk) {
          this.queue.shift();
          continue;
        }
        try {
          await this.upload(index, chunk, this.abort.signal);
          if (this.disposed) return;
          this.confirmed.add(index);
          this.queue.shift();
          attempt = 0;
          this.retrying = false;
          this.lastError = null;
          this.emit();
        } catch (err) {
          if (this.disposed) return;
          this.lastError = err;
          if (httpStatus(err) === 413) {
            this.halt("limit", err);
          } else if (isRetryable(err)) {
            this.retrying = true;
            this.emit();
            await this.sleep(Math.min(BASE_DELAY_MS * 2 ** attempt, MAX_DELAY_MS));
            attempt++;
          } else {
            this.halt("fatal", err);
          }
        }
      }
    } finally {
      this.running = false;
      if (!this.disposed) this.settleDrain();
    }
  }

  private halt(reason: HaltReason, err: unknown) {
    this.halted = reason;
    this.haltError = err;
    this.retrying = false;
    this.emit();
    // Tolak pemanggil drain() sekarang juga; antrean sisa diputuskan pemanggil
    // (mis. dropPending() setelah 413).
    const waiters = this.drainWaiters;
    this.drainWaiters = [];
    const haltErr = new UploadHaltedError(reason, err);
    waiters.forEach((w) => w.reject(haltErr));
  }
}
