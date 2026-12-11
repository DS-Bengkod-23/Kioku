"use client";

import React, { useState, useEffect, useCallback } from "react";
import { useParams, useRouter } from "next/navigation";
import { ArrowLeft, UserCircle, Calendar, MapPin, Trash2, Download, CheckCircle, Lock, HelpCircle, X } from "lucide-react";
import Link from "next/link";
import { toast } from "sonner";
import { cn, isDateOverdue, daysUntil, extractApiError, getApiErrorStatus, readUserProfile } from "@/lib/utils";
import type { ActionItemDTO, MeetingDeletedNotice, ParticipantResponse, TranscriptSegment } from "@/types";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@/components/ui/alert-dialog";

import UploadZone from "@/components/recording/UploadZone";
import ProcessingStatus from "@/components/recording/ProcessingStatus";
import AudioPlayer from "@/components/recording/AudioPlayer";
import LiveRecorder from "@/components/recording/LiveRecorder";
import { canRecord } from "@/lib/recorder/capabilities";
import ActionItemList from "@/components/notulen/ActionItemList";
import SummaryCard from "@/components/notulen/SummaryCard";
import TranscriptView from "@/components/notulen/TranscriptView";
import NotulenStatusBar from "@/components/notulen/NotulenStatusBar";
import AttendanceTable from "@/components/meetings/AttendanceTable";


import { useMeeting, useUpdateAttendance, useDeleteMeeting, useCompleteMeeting, useLockAttendance, useSelfCheckIn, useSubmitRsvp } from "@/hooks/useMeeting";
import { useUploadRecording, useRecordingStatus, useDeleteRecording } from "@/hooks/useRecording";
import { useUpdateActionItem, useCreateActionItem, useDeleteActionItem } from "@/hooks/useActionItems";
import { useAppConfig } from "@/hooks/useAppConfig";
import { useUpdateSummary, useRenameSpeakers } from "@/hooks/useNotulen";
import { downloadNotulenPdf } from "@/lib/api";

function formatDate(isoString: string) {
  return new Date(isoString).toLocaleDateString("id-ID", {
    weekday: "long", day: "numeric", month: "long", year: "numeric",
    hour: "2-digit", minute: "2-digit",
  });
}

function formatShortDate(date: Date) {
  return date.toLocaleDateString("id-ID", {
    day: "numeric", month: "short", year: "numeric",
  });
}

// Samain wording sama app/check-in/[token]/page.tsx biar konsisten antara view organizer & peserta
const IN_PROGRESS_STATUSES = ["queued", "transcribing", "diarizing", "extracting"];

const PROCESSING_LABEL: Record<string, string> = {
  queued: "Menunggu antrian...",
  transcribing: "Sedang transkripsi audio...",
  diarizing: "Mengidentifikasi pembicara...",
  extracting: "Membuat ringkasan...",
};

export default function MeetingDetailPage() {
  const { id } = useParams<{ id: string }>();
  const router = useRouter();
  const [activeTab, setActiveTab] = useState<"ringkasan" | "transkrip">("ringkasan");
  const [pollingEnabled, setPollingEnabled] = useState(false);
  const [isDownloadingPdf, setIsDownloadingPdf] = useState(false);

  const { data: meeting, isLoading, isError } = useMeeting(id);
  const { data: appConfig } = useAppConfig();
  const { data: recordingStatus, isStalled: isRecordingStalled } = useRecordingStatus(id, pollingEnabled);
  const { mutateAsync: uploadRecording, isPending: isUploading, progress: uploadProgress } = useUploadRecording(id);
  const { mutateAsync: deleteRecording, isPending: isDeletingRec } = useDeleteRecording(id);

  const recordingFilenameKey = `recording_filename_${id}`;
  const [recordingFileName, setRecordingFileName] = useState<string | null>(null);
  useEffect(() => {
    setRecordingFileName(localStorage.getItem(recordingFilenameKey));
  }, [recordingFilenameKey]);

  // Auto-enable polling saat refresh jika ML masih memproses
  useEffect(() => {
    if (IN_PROGRESS_STATUSES.includes(meeting?.processing_status)) {
      setPollingEnabled(true);
    }
  }, [meeting?.processing_status]);
  const { mutate: updateAttendance } = useUpdateAttendance(id);
  const { mutateAsync: selfCheckIn, isPending: isSelfCheckingIn } = useSelfCheckIn(id);
  const { mutateAsync: submitRsvp, isPending: isSubmittingRsvp } = useSubmitRsvp(id);
  const [showDeclineReason, setShowDeclineReason] = useState(false);
  const [declineReason, setDeclineReason] = useState("");
  const [selfCheckInBlocked, setSelfCheckInBlocked] = useState(false);

  // attendance_locked dari BE cuma ke-fetch sekali pas halaman dibuka — kalau
  // deadline (scheduled_at + duration_minutes) lewat SELAGI halaman ini masih
  // kebuka, attendance_locked yang lama gak keupdate sampai di-refresh manual.
  // Dicek ulang tiap menit sebagai cadangan di sisi FE, independen dari data BE.
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const interval = setInterval(() => setNow(Date.now()), 60000);
    return () => clearInterval(interval);
  }, []);
  const { mutate: updateActionItem, mutateAsync: updateActionItemAsync } = useUpdateActionItem(id);
  const { mutateAsync: createActionItem } = useCreateActionItem(id);
  const { mutateAsync: deleteActionItem } = useDeleteActionItem(id);
  const { mutateAsync: updateSummary, isPending: isSavingSummary } = useUpdateSummary(id);
  const { mutateAsync: renameSpeakers, isPending: isRenamingSpeakers } = useRenameSpeakers(id);
  const { mutateAsync: deleteMeeting, isPending: isDeletingMeeting } = useDeleteMeeting();
  const { mutateAsync: completeMeeting, isPending: isCompleting } = useCompleteMeeting(id);
  const { mutateAsync: lockAttendance, isPending: isLockingAttendance } = useLockAttendance(id);
  const [pendingUploadFile, setPendingUploadFile] = useState<File | null>(null);

  // Deteksi apakah user adalah organizer
  // localStorage hanya tersedia di browser (bukan saat SSR)
  const currentUserEmail = readUserProfile().email ?? null;
  const isOrganizer = meeting?.organizer?.email === currentUserEmail;
  const myParticipant = meeting?.participants?.find((p: ParticipantResponse) => p.email === currentUserEmail);

  // Cadangan FE buat deadline presensi — samain logikanya sama yang didokumentasikan
  // BE di docs/API_CONTRACT.md (attendance_locked = kunci manual ATAU scheduled_at +
  // duration_minutes lewat). `now` di-refresh tiap menit di atas.
  const isPastAttendanceDeadline = meeting
    ? now > new Date(meeting.scheduled_at).getTime() + meeting.duration_minutes * 60000
    : false;

  const executeUpload = async (file: File) => {
    const form = new FormData();
    form.append("file", file);
    try {
      await uploadRecording(form);
      localStorage.setItem(recordingFilenameKey, file.name);
      setRecordingFileName(file.name);
      setPollingEnabled(true);
      toast.success("Rekaman berhasil diupload, AI sedang memproses...");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Upload gagal. Coba lagi."));
    }
  };

  const handleUpload = async (file: File) => {
    // FE-8: kalau sudah ada notulen (draft/published), konfirmasi dulu sebelum
    // mengunggah rekaman pengganti yang akan menghapus ringkasan & action item AI.
    if (meeting?.notulen?.status != null) {
      setPendingUploadFile(file);
      return;
    }
    await executeUpload(file);
  };

  // Rekam langsung di browser (#34). Pilihan "Rekam di sini" hanya muncul kalau
  // browser memang bisa merekam — dicek di klien setelah mount (bukan saat SSR).
  const [recordSource, setRecordSource] = useState<"upload" | "record">("upload");
  const [isLiveRecording, setIsLiveRecording] = useState(false);
  const [browserCanRecord, setBrowserCanRecord] = useState(false);
  useEffect(() => {
    setBrowserCanRecord(canRecord());
  }, []);

  // Setelah backend selesai menggabungkan potongan, rekaman menjadi baris Recording
  // biasa — alur ProcessingStatus yang sama dengan upload mengambil alih dari sini.
  const handleLiveFinalized = useCallback(() => {
    const label = `Rekaman langsung · ${new Date().toLocaleString("id-ID", {
      day: "numeric", month: "short", hour: "2-digit", minute: "2-digit",
    })}`;
    localStorage.setItem(recordingFilenameKey, label);
    setRecordingFileName(label);
    setIsLiveRecording(false);
    setPollingEnabled(true);
    toast.success("Rekaman selesai, AI sedang memproses...");
  }, [recordingFilenameKey]);

  const handleDeleteRecording = async () => {
    try {
      await deleteRecording();
      localStorage.removeItem(recordingFilenameKey);
      setRecordingFileName(null);
      setPollingEnabled(false);
      toast.success("Rekaman berhasil dihapus.");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal menghapus rekaman."));
    }
  };

  const handleDeleteMeeting = async () => {
    try {
      await deleteMeeting(id);
      toast.success("Rapat berhasil dihapus.");
      router.push("/meetings");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal menghapus rapat."));
    }
  };

  const handleCompleteMeeting = async () => {
    try {
      await completeMeeting();
      toast.success("Rapat ditandai selesai. Presensi dikunci.");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal menyelesaikan rapat."));
    }
  };

  const handleMarkAttendance = (participantId: string, newStatus: "hadir" | "tidak_hadir") => {
    updateAttendance({ participantId, status: newStatus });
  };

  const handleSelfCheckIn = async () => {
    if (!myParticipant?.checkin_token) {
      toast.error("Presensi mandiri belum tersedia untuk akunmu. Gunakan link undangan dari email, atau hubungi organizer.");
      return;
    }
    try {
      await selfCheckIn(myParticipant.checkin_token);
      toast.success("Presensi berhasil dicatat!");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal melakukan presensi. Coba lagi."));
      // Hanya kunci UI check-in kalau backend memang bilang presensi ditutup (403).
      // Error lain (network, 500, dll) harus tetap bisa dicoba lagi.
      if (getApiErrorStatus(err) === 403) {
        setSelfCheckInBlocked(true);
      }
    }
  };

  const handleRsvp = async (response: "akan_hadir" | "tidak_hadir", reason?: string) => {
    try {
      await submitRsvp({ response, reason });
      toast.success(response === "akan_hadir" ? "Terima kasih, sampai jumpa di rapat!" : "Konfirmasi tersimpan.");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal menyimpan konfirmasi kehadiran. Coba lagi."));
    }
  };

  const handleLockAttendance = async () => {
    try {
      await lockAttendance();
      toast.success("Presensi berhasil dikunci.");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal mengunci presensi."));
    }
  };

  const handleToggleTask = (taskId: string | number) => {
    const item = meeting?.action_items?.find((a: ActionItemDTO) => a.id === taskId);
    if (!item) return;
    const newStatus = item.status === "done" ? "open" : "done";
    updateActionItem({ id: String(taskId), status: newStatus });
  };

  const handleAssignTask = async (taskId: string | number, assigneeId: string) => {
    try {
      await updateActionItemAsync({ id: String(taskId), assigneeId: assigneeId || null });
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal assign action item. Pastikan kamu adalah organizer."));
    }
  };

  const handleSetDueDate = async (taskId: string | number, dueDate: string | null) => {
    try {
      await updateActionItemAsync({ id: String(taskId), dueDate });
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal ubah deadline. Pastikan kamu adalah organizer."));
    }
  };

  const handleDownloadPdf = async () => {
    setIsDownloadingPdf(true);
    try {
      await downloadNotulenPdf(id, meeting?.title ?? id);
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal mengunduh notulen PDF."));
    } finally {
      setIsDownloadingPdf(false);
    }
  };

  const handleCreateActionItem = async (data: { task: string; assigneeParticipantId: string | null; dueDate: string | null }) => {
    try {
      await createActionItem({ task: data.task, assignee_participant_id: data.assigneeParticipantId, due_date: data.dueDate });
      toast.success("Action item berhasil ditambahkan.");
    } catch (err: unknown) {
      toast.error(extractApiError(err, "Gagal menambahkan action item."));
    }
  };

  const handleEditTask = async (taskId: string | number, task: string) => {
    try {
      await updateActionItemAsync({ id: String(taskId), task });
    } catch (err) {
      toast.error(extractApiError(err, "Gagal mengubah action item."));
      throw err;
    }
  };

  const handleDeleteTask = async (taskId: string | number) => {
    try {
      await deleteActionItem(String(taskId));
      toast.success("Action item berhasil dihapus.");
    } catch (err) {
      toast.error(extractApiError(err, "Gagal menghapus action item."));
    }
  };

  const handleDismissReview = async (taskId: string | number) => {
    try {
      await updateActionItemAsync({ id: String(taskId), dismissReview: true });
    } catch (err) {
      toast.error(extractApiError(err, "Gagal menandai action item."));
    }
  };

  const handleSaveSummary = async (data: { tldr: string; decisions: string[]; topics: string[] }) => {
    try {
      await updateSummary(data);
      toast.success("Ringkasan berhasil disimpan.");
    } catch (err) {
      toast.error(extractApiError(err, "Gagal menyimpan ringkasan."));
      throw err;
    }
  };

  const handleRenameSpeakers = async (renames: Record<string, string>) => {
    try {
      await renameSpeakers(renames);
      toast.success("Nama speaker berhasil diperbarui.");
    } catch (err) {
      toast.error(extractApiError(err, "Gagal mengganti nama speaker."));
      throw err;
    }
  };

  // Map participants ke format AttendanceTable
  const attendanceData = (meeting?.participants ?? []).map((p: ParticipantResponse) => {
    const rawStatus = p.attendance_status ?? "pending";
    // "Izin" cuma dipakai selama belum ada check-in beneran (rawStatus masih
    // "pending") — begitu attendance_status jadi hadir/tidak_hadir (ground
    // truth dari check-in), itu yang menang, bukan RSVP.
    const isRsvpDeclinedPending = rawStatus === "pending" && p.rsvp_status === "tidak_hadir";
    const status =
      rawStatus === "hadir" ? "Hadir" :
      rawStatus === "tidak_hadir" ? "Tidak Hadir" :
      isRsvpDeclinedPending ? "Izin" : "Belum Hadir";
    return {
      id: String(p.id),
      name: p.name || p.email?.split("@")[0] || "Tanpa Nama",
      email: p.email,
      status: status as "Hadir" | "Tidak Hadir" | "Belum Hadir" | "Izin",
      rawStatus,
      rsvpReason: isRsvpDeclinedPending ? (p.rsvp_reason ?? null) : null,
    };
  });

  const getActionItemPriority = (dueDate?: string | null): "Tinggi" | "Sedang" | "Rendah" => {
    if (!dueDate) return "Rendah";
    const diff = daysUntil(dueDate);
    if (diff < 0) return "Tinggi";
    if (diff <= 3) return "Sedang";
    return "Rendah";
  };

  // Map action items ke format ActionItemList
  const actionItems = (meeting?.action_items ?? []).map((item: ActionItemDTO) => {
    const isOverdue = item.due_date && isDateOverdue(item.due_date);
    const status =
      item.status === "done" ? "Selesai" :
      isOverdue ? "Terlambat" : "Aktif";
    return {
      id: item.id,
      task: item.task,
      assignee: item.assignee?.name || "Belum di-assign",
      assigneeId: item.assignee_participant_id ?? null,
      dueDate: item.due_date ?? undefined,
      status,
      priority: getActionItemPriority(item.due_date),
      needsReview: item.needs_review ?? false,
      aiAssigneeText: item.ai_assignee_text ?? null,
      aiDueDateText: item.ai_due_date_text ?? null,
    };
  }).sort((a: { dueDate?: string }, b: { dueDate?: string }) => {
    if (!a.dueDate && !b.dueDate) return 0;
    if (!a.dueDate) return 1;
    if (!b.dueDate) return -1;
    return new Date(a.dueDate).getTime() - new Date(b.dueDate).getTime();
  });

  const participantOptions = (meeting?.participants ?? []).map((p: ParticipantResponse) => ({
    id: String(p.id),
    name: p.name || p.email?.split("@")[0] || "Tanpa Nama",
  }));

  // Tentukan status proses rekaman
  const processingStatus = recordingStatus?.processing_status ?? meeting?.processing_status;
  const steps = recordingStatus?.steps;

  const mapProcessStatus = () => {
    if (isUploading) return "uploading";
    if (processingStatus === "completed") return "ready";
    return "processing";
  };

  const hasRecording = !!meeting?.recording;
  const showProcessing = hasRecording || isUploading;
  const isFailed = processingStatus === "failed";
  const processingError = recordingStatus?.error ?? null;

  if (isLoading) {
    return (
      <div className="w-full min-h-screen bg-ink-50 flex items-center justify-center text-ink-500 text-xs font-medium">
        Memuat detail data rapat...
      </div>
    );
  }

  if (isError || !meeting) {
    return (
      <div className="w-full min-h-screen bg-ink-50 flex flex-col items-center justify-center gap-4">
        <p className="text-rose-400 text-sm">Rapat tidak ditemukan atau terjadi kesalahan.</p>
        <Link href="/meetings" className="text-brand-600 text-xs hover:underline">← Kembali ke Dashboard</Link>
      </div>
    );
  }

  // GET /meetings/{id} bisa balikin bentuk ini kalau meeting di-soft-delete admin
  // (lihat plan/admin-role-frontend-handoff.md) — HARUS dicek sebelum baca field
  // MeetingDetail lain (participants, organizer, dst.), karena field itu gak ada
  // sama sekali di bentuk response ini.
  if ("deleted" in meeting && (meeting as MeetingDeletedNotice).deleted === true) {
    return (
      <div className="w-full min-h-screen bg-ink-50 flex flex-col items-center justify-center gap-4">
        <p className="text-ink-500 text-sm max-w-md text-center">{(meeting as MeetingDeletedNotice).message}</p>
        <Link href="/meetings" className="text-brand-600 text-xs hover:underline">← Kembali ke Dashboard</Link>
      </div>
    );
  }

  return (
    <main className="bg-ink-50 min-h-screen text-ink-900 pb-16 px-6">
      <div className="max-w-7xl mx-auto pt-6">

        <Link href="/meetings" className="inline-flex items-center gap-2 text-ink-500 hover:text-ink-900 transition text-xs font-medium mb-6">
          <ArrowLeft size={16} /> Kembali ke Dashboard
        </Link>

        <div className="flex items-start justify-between mb-8 animate-in fade-in-0 slide-in-from-bottom-3 duration-300">
          <h1 className="font-display text-2xl font-bold text-ink-900">{meeting.title}</h1>
          {isOrganizer && (
            <div className="flex items-center gap-2">
              <Link
                href={`/meetings/${id}/edit`}
                className="text-xs font-semibold text-brand-600 border border-brand-200 px-4 py-2 rounded-xl hover:bg-brand-50 transition"
              >
                Edit Rapat
              </Link>
              {meeting.status === "scheduled" && !meeting.attendance_locked && (
                <AlertDialog>
                  <AlertDialogTrigger asChild>
                    <button className="text-xs font-semibold text-brand-600 border border-brand-200 px-4 py-2 rounded-xl hover:bg-brand-50 transition flex items-center gap-1.5">
                      <Lock size={13} /> Kunci Presensi
                    </button>
                  </AlertDialogTrigger>
                  <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
                    <AlertDialogHeader>
                      <AlertDialogTitle>Kunci Presensi Sekarang?</AlertDialogTitle>
                      <AlertDialogDescription className="text-ink-500">
                        Peserta yang belum check-in tidak akan bisa check-in lagi setelah ini. Tindakan ini tidak dapat dibatalkan.
                      </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                      <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50">
                        Batalkan
                      </AlertDialogCancel>
                      <AlertDialogAction
                        onClick={handleLockAttendance}
                        disabled={isLockingAttendance}
                        className="bg-brand-900 hover:bg-brand-800 text-white border-0 disabled:opacity-50"
                      >
                        {isLockingAttendance ? "Memproses..." : "Ya, Kunci Presensi"}
                      </AlertDialogAction>
                    </AlertDialogFooter>
                  </AlertDialogContent>
                </AlertDialog>
              )}
              {meeting.status === "scheduled" && (
                <AlertDialog>
                  <AlertDialogTrigger asChild>
                    <button className="text-xs font-semibold text-emerald-600 border border-emerald-200 px-4 py-2 rounded-xl hover:bg-emerald-50 transition flex items-center gap-1.5">
                      <CheckCircle size={13} /> Tandai Selesai
                    </button>
                  </AlertDialogTrigger>
                  <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
                    <AlertDialogHeader>
                      <AlertDialogTitle>Tandai Rapat Selesai?</AlertDialogTitle>
                      <AlertDialogDescription className="text-ink-500">
                        Presensi akan dikunci. Peserta yang belum hadir otomatis ditandai &quot;Tidak Hadir&quot;. Tindakan ini tidak dapat dibatalkan.
                      </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                      <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50">
                        Batalkan
                      </AlertDialogCancel>
                      <AlertDialogAction
                        onClick={handleCompleteMeeting}
                        disabled={isCompleting}
                        className="bg-emerald-600 hover:bg-emerald-500 text-white border-0 disabled:opacity-50"
                      >
                        {isCompleting ? "Memproses..." : "Ya, Selesaikan"}
                      </AlertDialogAction>
                    </AlertDialogFooter>
                  </AlertDialogContent>
                </AlertDialog>
              )}
              <AlertDialog>
                <AlertDialogTrigger asChild>
                  <button className="text-xs font-semibold text-rose-600 border border-rose-200 px-4 py-2 rounded-xl hover:bg-rose-50 transition flex items-center gap-1.5">
                    <Trash2 size={13} /> Hapus Rapat
                  </button>
                </AlertDialogTrigger>
                <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
                  <AlertDialogHeader>
                    <AlertDialogTitle>Hapus Rapat?</AlertDialogTitle>
                    <AlertDialogDescription className="text-ink-500">
                      Tindakan ini tidak dapat dibatalkan. Semua data rapat termasuk rekaman, transkrip, dan action items akan dihapus secara permanen.
                    </AlertDialogDescription>
                  </AlertDialogHeader>
                  <AlertDialogFooter>
                    <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50 hover:text-ink-900">
                      Batalkan
                    </AlertDialogCancel>
                    <AlertDialogAction
                      onClick={handleDeleteMeeting}
                      disabled={isDeletingMeeting}
                      className="bg-rose-600 hover:bg-rose-500 text-white border-0 disabled:opacity-50"
                    >
                      {isDeletingMeeting ? "Menghapus..." : "Ya, Hapus Rapat"}
                    </AlertDialogAction>
                  </AlertDialogFooter>
                </AlertDialogContent>
              </AlertDialog>
            </div>
          )}
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-3 gap-6 animate-in fade-in-0 slide-in-from-bottom-3 duration-300 delay-75">

          {/* ====== KOLOM KIRI ====== */}
          <div className="space-y-6">

            {/* Upload Rekaman */}
            {isOrganizer && (
              <section className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6">
                <div className="flex items-center justify-between mb-4">
                  <h2 className="text-xs font-bold text-brand-600 uppercase tracking-wider">Upload Rekaman</h2>
                  {hasRecording && (
                    <AlertDialog>
                      <AlertDialogTrigger asChild>
                        <button
                          disabled={isDeletingRec}
                          className="text-rose-400 hover:text-rose-300 transition disabled:opacity-50"
                          title="Hapus rekaman"
                        >
                          <Trash2 size={15} />
                        </button>
                      </AlertDialogTrigger>
                      <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
                        <AlertDialogHeader>
                          <AlertDialogTitle>Hapus file audio?</AlertDialogTitle>
                          <AlertDialogDescription className="text-ink-500">
                            Hapus file audio? Notulen, transkrip, dan action item tetap tersimpan.
                          </AlertDialogDescription>
                        </AlertDialogHeader>
                        <AlertDialogFooter>
                          <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50">
                            Batal
                          </AlertDialogCancel>
                          <AlertDialogAction
                            onClick={handleDeleteRecording}
                            disabled={isDeletingRec}
                            className="bg-rose-600 hover:bg-rose-500 text-white border-0 disabled:opacity-50"
                          >
                            {isDeletingRec ? "Menghapus..." : "Hapus audio"}
                          </AlertDialogAction>
                        </AlertDialogFooter>
                      </AlertDialogContent>
                    </AlertDialog>
                  )}
                </div>
                {!showProcessing ? (
                  <div className="space-y-4">
                    {browserCanRecord && (
                      <div
                        role="tablist"
                        aria-label="Cara menambahkan rekaman"
                        className="grid grid-cols-2 gap-1 rounded-xl bg-ink-100 p-1"
                      >
                        {([
                          ["upload", "Unggah file"],
                          ["record", "Rekam di sini"],
                        ] as const).map(([value, label]) => (
                          <button
                            key={value}
                            type="button"
                            role="tab"
                            aria-selected={recordSource === value}
                            disabled={isLiveRecording && value !== recordSource}
                            onClick={() => setRecordSource(value)}
                            className={cn(
                              "rounded-lg py-1.5 text-[11px] font-semibold transition disabled:cursor-not-allowed disabled:opacity-50",
                              recordSource === value
                                ? "bg-white text-brand-700 shadow-sm"
                                : "text-ink-500 hover:text-ink-700"
                            )}
                          >
                            {label}
                          </button>
                        ))}
                      </div>
                    )}
                    {browserCanRecord && recordSource === "record" ? (
                      <LiveRecorder
                        meetingId={id}
                        onFinalized={handleLiveFinalized}
                        onBusyChange={setIsLiveRecording}
                      />
                    ) : (
                      <UploadZone onUpload={handleUpload} />
                    )}
                  </div>
                ) : isFailed ? (
                  <div className="rounded-xl bg-rose-50 border border-rose-200 p-4 text-center space-y-2">
                    <p className="text-xs font-bold text-rose-600">Proses gagal</p>
                    {processingError && (
                      <p className="text-[11px] text-rose-500 font-mono break-all">{processingError}</p>
                    )}
                    <button
                      onClick={handleDeleteRecording}
                      disabled={isDeletingRec}
                      className="text-[11px] text-rose-600 hover:text-rose-700 underline transition mt-1"
                    >
                      Hapus dan coba upload ulang
                    </button>
                  </div>
                ) : (
                  <ProcessingStatus
                    status={mapProcessStatus()}
                    progress={isUploading ? uploadProgress : 100}
                    fileName={recordingFileName}
                  />
                )}
                {!isFailed && isRecordingStalled && (
                  <p className="mt-2 text-[11px] text-amber-600">
                    Pemrosesan berjalan lebih lama dari biasanya. Coba muat ulang halaman,
                    atau hubungi admin kalau status tidak berubah.
                  </p>
                )}
                {!isFailed && steps && (
                  <div className="mt-3 space-y-1">
                    {Object.entries(steps).map(([step, val]) => (
                      <div key={step} className="flex items-center justify-between text-[11px] text-ink-500">
                        <span className="capitalize">{step.replace(/_/g, " ")}</span>
                        <span className={cn(
                          val === "completed" ? "text-emerald-700" :
                          val === "in_progress" ? "text-amber-700" : "text-ink-500"
                        )}>{String(val)}</span>
                      </div>
                    ))}
                  </div>
                )}
              </section>
            )}

            {/* Rekaman Audio — kebalik dari Upload Rekaman, ini kelihatan buat semua
                (organizer & peserta), bukan cuma organizer, karena dengerin ulang
                rekaman itu kebutuhan siapa aja yang ikut rapat, bukan cuma yang upload. */}
            {hasRecording && (
              <section className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6">
                <h2 className="text-xs font-bold text-brand-600 uppercase tracking-wider mb-4">Rekaman Audio</h2>
                {meeting.recording?.audio_deleted_at ? (
                  <p className="text-xs text-ink-500 leading-relaxed">
                    Audio rekaman ini sudah dihapus otomatis pada{" "}
                    {formatShortDate(new Date(meeting.recording.audio_deleted_at))} untuk menghemat penyimpanan. Transkrip dan notulen tetap tersedia.
                  </p>
                ) : (
                  <>
                    <AudioPlayer meetingId={id} />
                    {appConfig && appConfig.recording_audio_retention_days > 0 && meeting.recording?.uploaded_at && (
                      <p className="mt-2.5 text-[11px] text-ink-400 leading-relaxed">
                        Audio akan dihapus otomatis {appConfig.recording_audio_retention_days} hari setelah diupload (sekitar{" "}
                        {formatShortDate(
                          new Date(
                            new Date(meeting.recording.uploaded_at).getTime() +
                              appConfig.recording_audio_retention_days * 86_400_000
                          )
                        )}
                        ).
                      </p>
                    )}
                  </>
                )}
              </section>
            )}

            {/* Informasi Rapat */}
            <section className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6 space-y-4">
              <h2 className="text-xs font-bold text-brand-600 uppercase tracking-wider border-b border-ink-200 pb-3">Informasi Rapat</h2>
              <div className="text-xs space-y-3.5 text-ink-700">
                <p className="flex items-center gap-2.5"><UserCircle className="text-brand-600" size={15} /> {meeting.organizer?.name}</p>
                <p className="flex items-center gap-2.5"><Calendar className="text-brand-600" size={15} /> {formatDate(meeting.scheduled_at)}</p>
                <p className="flex items-center gap-2.5"><MapPin className="text-brand-600" size={15} /> {meeting.location || "–"}</p>
              </div>
              {meeting.description && (
                <div className="pt-3 border-t border-ink-200 space-y-1.5">
                  <p className="text-[10px] font-bold text-ink-500 uppercase tracking-wider">Deskripsi</p>
                  <p className="text-xs text-ink-700 leading-relaxed">{meeting.description}</p>
                </div>
              )}
              {meeting.agenda_text && (
                <div className="pt-3 border-t border-ink-200 space-y-1.5">
                  <p className="text-[10px] font-bold text-ink-500 uppercase tracking-wider">Agenda</p>
                  <p className="text-xs text-ink-700 leading-relaxed whitespace-pre-line">{meeting.agenda_text}</p>
                </div>
              )}
            </section>

            {/* RSVP — konfirmasi kehadiran SEBELUM hari-H, beda dari "Presensi Saya"
                di bawah yang nyatet kehadiran beneran pas hari-H. Cuma relevan
                selama meeting belum berlangsung. */}
            {!isOrganizer && myParticipant && meeting.status === "scheduled" && (
              <section className="bg-white border border-ink-200 shadow-sm rounded-2xl overflow-hidden">
                <div className="px-6 py-3.5 border-b border-ink-200 flex items-center gap-2">
                  <HelpCircle size={14} className="text-brand-500" />
                  <h2 className="text-xs font-bold text-brand-600 uppercase tracking-wider">Konfirmasi Kehadiran</h2>
                </div>
                <div className="p-6">
                  {myParticipant.rsvp_status === "akan_hadir" ? (
                    <div className="flex items-center gap-4 bg-emerald-50 border border-emerald-100 rounded-xl p-4">
                      <div className="h-10 w-10 rounded-full bg-emerald-500 text-white flex items-center justify-center shrink-0">
                        <CheckCircle size={20} />
                      </div>
                      <div>
                        <p className="text-sm font-bold text-emerald-700">Kamu konfirmasi akan hadir</p>
                        <p className="text-xs text-emerald-600 mt-0.5">Sampai jumpa di rapat!</p>
                      </div>
                    </div>
                  ) : myParticipant.rsvp_status === "tidak_hadir" ? (
                    <div className="flex items-start gap-4 bg-ink-50 border border-ink-200 rounded-xl p-4">
                      <div className="h-10 w-10 rounded-full bg-ink-300 text-white flex items-center justify-center shrink-0">
                        <X size={18} />
                      </div>
                      <div>
                        <p className="text-sm font-bold text-ink-600">Kamu konfirmasi tidak hadir</p>
                        {myParticipant.rsvp_reason ? (
                          <p className="text-xs text-ink-500 mt-0.5">Keterangan: {myParticipant.rsvp_reason}</p>
                        ) : (
                          <p className="text-xs text-ink-400 mt-0.5">Organizer sudah diberi tahu.</p>
                        )}
                      </div>
                    </div>
                  ) : showDeclineReason ? (
                    <div className="space-y-3">
                      <label className="text-xs text-ink-500">
                        Boleh kasih keterangan kenapa gak bisa hadir? (opsional, misal &quot;izin sakit&quot;)
                      </label>
                      <textarea
                        rows={2}
                        value={declineReason}
                        onChange={(e) => setDeclineReason(e.target.value)}
                        placeholder="Izin sakit / ada acara lain / dst."
                        className="w-full bg-white border border-ink-300 rounded-xl py-2.5 px-4 outline-none text-sm text-ink-900 placeholder-ink-400 focus:border-brand-500 focus:ring-1 focus:ring-brand-500/20 transition resize-none"
                      />
                      <div className="flex gap-3">
                        <button
                          onClick={() => setShowDeclineReason(false)}
                          disabled={isSubmittingRsvp}
                          className="flex-1 bg-white border border-ink-300 hover:bg-ink-50 disabled:opacity-60 text-ink-700 font-semibold text-sm py-2.5 px-4 rounded-xl transition-all"
                        >
                          Batal
                        </button>
                        <button
                          onClick={() => handleRsvp("tidak_hadir", declineReason.trim() || undefined)}
                          disabled={isSubmittingRsvp}
                          className="flex-1 bg-ink-700 hover:bg-ink-800 disabled:opacity-60 text-white font-semibold text-sm py-2.5 px-4 rounded-xl transition-all"
                        >
                          {isSubmittingRsvp ? "Mengirim..." : "Kirim Konfirmasi"}
                        </button>
                      </div>
                    </div>
                  ) : (
                    <div className="space-y-3">
                      <p className="text-xs text-ink-500">Apakah kamu akan hadir di rapat ini?</p>
                      <div className="flex gap-3">
                        <button
                          onClick={() => handleRsvp("akan_hadir")}
                          disabled={isSubmittingRsvp}
                          className="flex-1 bg-brand-900 hover:bg-brand-800 disabled:opacity-60 text-white font-semibold text-sm py-2.5 px-4 rounded-xl transition-all"
                        >
                          Ya, akan hadir
                        </button>
                        <button
                          onClick={() => setShowDeclineReason(true)}
                          disabled={isSubmittingRsvp}
                          className="flex-1 bg-white border border-ink-300 hover:bg-ink-50 disabled:opacity-60 text-ink-700 font-semibold text-sm py-2.5 px-4 rounded-xl transition-all"
                        >
                          Tidak bisa hadir
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              </section>
            )}

            {/* Presensi Saya (khusus peserta yang login lewat akun sendiri) */}
            {!isOrganizer && myParticipant && (
              <section className="bg-white border border-ink-200 shadow-sm rounded-2xl overflow-hidden">
                <div className="px-6 py-3.5 border-b border-ink-200 flex items-center gap-2">
                  <CheckCircle size={14} className="text-brand-500" />
                  <h2 className="text-xs font-bold text-brand-600 uppercase tracking-wider">Presensi Saya</h2>
                </div>
                <div className="p-6">
                  {myParticipant.attendance_status === "hadir" ? (
                    <div className="flex items-center gap-4 bg-emerald-50 border border-emerald-100 rounded-xl p-4">
                      <div className="h-10 w-10 rounded-full bg-emerald-500 text-white flex items-center justify-center shrink-0">
                        <CheckCircle size={20} />
                      </div>
                      <div>
                        <p className="text-sm font-bold text-emerald-700">Kehadiran Tercatat</p>
                        <p className="text-xs text-emerald-600 mt-0.5">Terima kasih sudah hadir di rapat ini.</p>
                      </div>
                    </div>
                  ) : meeting.attendance_locked || selfCheckInBlocked || isPastAttendanceDeadline ? (
                    <div className="flex items-center gap-4 bg-rose-50 border border-rose-100 rounded-xl p-4">
                      <div className="h-10 w-10 rounded-full bg-rose-500 text-white flex items-center justify-center shrink-0">
                        <Lock size={18} />
                      </div>
                      <div>
                        <p className="text-sm font-bold text-rose-700">Presensi Ditutup</p>
                        <p className="text-xs text-rose-500 mt-0.5">Waktu check-in sudah berakhir.</p>
                      </div>
                    </div>
                  ) : (
                    <button
                      onClick={handleSelfCheckIn}
                      disabled={isSelfCheckingIn}
                      className="w-full bg-brand-900 hover:bg-brand-800 disabled:opacity-60 text-white font-semibold text-sm py-3.5 px-4 rounded-xl transition-all flex items-center justify-center gap-2"
                    >
                      <CheckCircle size={15} /> {isSelfCheckingIn ? "Memproses..." : "Presensi Sekarang"}
                    </button>
                  )}
                </div>
              </section>
            )}

            {/* Kehadiran */}
            <section className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6">
              <AttendanceTable
                participants={attendanceData}
                onMarkAttendance={isOrganizer ? handleMarkAttendance : undefined}
              />
            </section>
          </div>

          {/* ====== KOLOM KANAN ====== */}
          <div className="lg:col-span-2 space-y-6">

            {meeting.notulen && (
              <NotulenStatusBar
                notulen={meeting.notulen}
                isOrganizer={isOrganizer}
                meetingId={id}
              />
            )}

            {/* Tab Ringkasan / Transkrip */}
            <section className="bg-white border border-ink-200 shadow-sm rounded-2xl overflow-hidden">
              <div className="flex items-center gap-2 p-1 bg-ink-100 border-b border-ink-200">
                <div className="flex flex-1">
                  {(["ringkasan", "transkrip"] as const).map((tab) => (
                    <button
                      key={tab}
                      onClick={() => setActiveTab(tab)}
                      className={cn("flex-1 py-2.5 text-xs font-bold rounded-xl transition capitalize",
                        activeTab === tab ? "bg-brand-600 text-white" : "text-ink-500 hover:text-ink-700"
                      )}
                    >
                      {tab === "ringkasan" ? "Ringkasan AI" : "Transkrip Audio"}
                    </button>
                  ))}
                </div>
                {meeting.summary != null && (
                  <button
                    onClick={handleDownloadPdf}
                    disabled={isDownloadingPdf}
                    className="flex items-center gap-1.5 px-3 py-2 rounded-xl bg-white border border-ink-200 text-ink-600 hover:text-brand-700 hover:border-brand-300 text-xs font-semibold transition disabled:opacity-50 shrink-0"
                    title="Download Notulen PDF"
                  >
                    <Download size={13} />
                    {isDownloadingPdf ? "Mengunduh..." : "PDF"}
                  </button>
                )}
              </div>
              <div className="p-6 min-h-[320px]">
                {meeting.summary || meeting.transcript ? (
                  <div className="animate-in fade-in duration-300">
                    {activeTab === "ringkasan" && meeting.summary ? (
                      <SummaryCard
                        summary={{
                          executiveSummary: meeting.summary.tldr,
                          highlights: meeting.summary.decisions ?? [],
                          topics: meeting.summary.topics ?? [],
                        }}
                        onSave={isOrganizer ? handleSaveSummary : undefined}
                        isSaving={isSavingSummary}
                      />
                    ) : activeTab === "transkrip" && meeting.transcript ? (
                      <TranscriptView
                        lines={(meeting.transcript.segments ?? []).map((s: TranscriptSegment) => ({
                          timestamp: `${Math.floor(s.start / 60).toString().padStart(2, "0")}:${Math.floor(s.start % 60).toString().padStart(2, "0")}.0`,
                          speakerId: s.speaker,
                          speakerName: s.speaker,
                          text: s.text,
                        }))}
                        onRenameSpeakers={isOrganizer ? handleRenameSpeakers : undefined}
                        isRenaming={isRenamingSpeakers}
                      />
                    ) : (
                      <p className="text-ink-500 text-xs italic text-center mt-16">Data belum tersedia.</p>
                    )}
                  </div>
                ) : (
                  <div className="flex items-center justify-center h-[260px] text-ink-500 text-xs italic text-center px-6">
                    {isFailed
                      ? "Notulen gagal dibuat — lihat detail error di kartu rekaman."
                      : processingStatus && IN_PROGRESS_STATUSES.includes(processingStatus)
                      ? PROCESSING_LABEL[processingStatus] ?? "AI sedang memproses..."
                      : !isOrganizer && (meeting.notulen?.status === "draft" || (processingStatus === "completed" && meeting.notulen?.status !== "published"))
                      ? "Notulen sedang ditinjau organizer."
                      : "Silakan unggah rekaman audio rapat untuk memicu notulen AI."}
                  </div>
                )}
              </div>
            </section>

            {/* Action Items */}
            <section className="bg-white border border-ink-200 shadow-sm rounded-2xl p-6">
              <h2 className="text-xs font-bold text-brand-600 uppercase tracking-wider mb-4">Action Items</h2>
              <ActionItemList
                items={actionItems}
                onToggle={handleToggleTask}
                participants={participantOptions}
                onAssign={isOrganizer ? handleAssignTask : undefined}
                onAdd={isOrganizer ? handleCreateActionItem : undefined}
                onSetDueDate={isOrganizer ? handleSetDueDate : undefined}
                onEditTask={isOrganizer ? handleEditTask : undefined}
                onDelete={isOrganizer ? handleDeleteTask : undefined}
                onDismissReview={isOrganizer ? handleDismissReview : undefined}
              />
            </section>

          </div>
        </div>
      </div>

      {/* Dialog konfirmasi ganti rekaman saat notulen sudah ada (FE-8) */}
      <AlertDialog
        open={pendingUploadFile !== null}
        onOpenChange={(open) => {
          if (!open) setPendingUploadFile(null);
        }}
      >
        <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
          <AlertDialogHeader>
            <AlertDialogTitle>Ganti rekaman?</AlertDialogTitle>
            <AlertDialogDescription className="text-ink-500">
              Mengganti rekaman akan menghapus ringkasan dan action item hasil AI, termasuk hasil edit dan statusnya. Notulen kembali menjadi draft dan harus dipublikasikan ulang. Lanjutkan?
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50">
              Batal
            </AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                const file = pendingUploadFile;
                setPendingUploadFile(null);
                if (file) executeUpload(file);
              }}
              className="bg-brand-900 hover:bg-brand-800 text-white border-0"
            >
              Lanjutkan
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </main>
  );
}
