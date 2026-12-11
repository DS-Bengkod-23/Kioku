"use client";

import React from "react";
import { AlertTriangle, CheckCircle2, Clock, Loader2, Send } from "lucide-react";
import { toast } from "sonner";
import type { NotulenMeta } from "@/types";
import { usePublishNotulen, useResendNotulen } from "@/hooks/useNotulen";
import { extractApiError } from "@/lib/utils";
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

interface NotulenStatusBarProps {
  notulen: NotulenMeta;
  isOrganizer: boolean;
  meetingId: string;
}

function formatDateTime(iso: string) {
  return new Date(iso).toLocaleDateString("id-ID", {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export default function NotulenStatusBar({
  notulen,
  isOrganizer,
  meetingId,
}: NotulenStatusBarProps) {
  const { mutateAsync: publishNotulen, isPending: isPublishing } = usePublishNotulen(meetingId);
  const { mutateAsync: resendNotulen, isPending: isResending } = useResendNotulen(meetingId);

  if (!notulen.status) return null;

  const handlePublish = async () => {
    try {
      await publishNotulen();
      toast.success("Notulen dipublikasikan. Email sedang dikirim ke peserta.");
    } catch (err) {
      toast.error(extractApiError(err, "Gagal mempublikasikan notulen."));
    }
  };

  const handleResend = async () => {
    try {
      const updated = await resendNotulen();
      const version = updated?.current_version ?? (notulen.current_version ?? 1) + 1;
      toast.success(`Versi ${version} sedang dikirim ke peserta.`);
    } catch (err) {
      toast.error(extractApiError(err, "Gagal mengirim ulang notulen."));
    }
  };

  // Peserta view
  if (!isOrganizer) {
    if (notulen.status === "draft") {
      return (
        <div className="flex items-center gap-3 rounded-2xl border border-amber-200 bg-amber-50 px-5 py-3.5 text-xs text-amber-800">
          <Clock size={15} className="shrink-0 text-amber-600" />
          <p className="font-medium">Notulen sedang ditinjau organizer.</p>
        </div>
      );
    }

    return (
      <div className="flex items-center gap-2.5 rounded-2xl border border-ink-200 bg-white px-5 py-3 text-xs text-ink-600 shadow-sm">
        <CheckCircle2 size={14} className="shrink-0 text-emerald-500" />
        <span className="font-semibold text-ink-800">
          Versi {notulen.current_version ?? 1}
        </span>
        {notulen.has_unsent_changes && notulen.edited_at && (
          <span className="text-ink-500">
            · Diperbarui {formatDateTime(notulen.edited_at)}
          </span>
        )}
      </div>
    );
  }

  // Organizer view: Draft
  if (notulen.status === "draft") {
    const hasNeedsReview = notulen.needs_review_count > 0;
    return (
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3 rounded-2xl border border-amber-200 bg-amber-50 px-5 py-4 shadow-sm">
        <div className="flex items-start gap-2.5 text-xs text-amber-900">
          <AlertTriangle size={15} className="mt-0.5 shrink-0 text-amber-600" />
          <p className="font-medium leading-relaxed">
            Draft — belum terlihat oleh peserta. Periksa hasil AI lalu publikasikan.
          </p>
        </div>

        <AlertDialog>
          <AlertDialogTrigger asChild>
            <button
              type="button"
              disabled={isPublishing}
              className="inline-flex items-center justify-center gap-1.5 shrink-0 rounded-xl bg-brand-900 px-4 py-2 text-xs font-semibold text-white transition hover:bg-brand-800 disabled:opacity-50"
            >
              {isPublishing ? (
                <Loader2 size={13} className="animate-spin" />
              ) : (
                <Send size={13} />
              )}
              {isPublishing ? "Mempublikasikan..." : "Publikasikan notulen"}
            </button>
          </AlertDialogTrigger>
          <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
            <AlertDialogHeader>
              <AlertDialogTitle>Publikasikan notulen</AlertDialogTitle>
              <AlertDialogDescription className="text-ink-600">
                {hasNeedsReview
                  ? `Masih ada ${notulen.needs_review_count} action item yang perlu dicek. Tetap publikasikan?`
                  : "Notulen akan dikirim ke semua peserta lewat email. Lanjutkan?"}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50">
                {hasNeedsReview ? "Periksa dulu" : "Batal"}
              </AlertDialogCancel>
              <AlertDialogAction
                onClick={handlePublish}
                disabled={isPublishing}
                className="bg-brand-900 hover:bg-brand-800 text-white border-0 disabled:opacity-50"
              >
                {hasNeedsReview ? "Tetap publikasikan" : "Publikasikan notulen"}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </div>
    );
  }

  // Organizer view: Published
  const currentVersion = notulen.current_version ?? 1;
  const nextVersion = currentVersion + 1;

  return (
    <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3 rounded-2xl border border-ink-200 bg-white px-5 py-4 shadow-sm">
      <div className="space-y-1 text-xs">
        <div className="flex items-center gap-2 text-ink-800 font-semibold">
          <CheckCircle2 size={14} className="shrink-0 text-emerald-500" />
          <span>
            Versi {currentVersion}
            {notulen.last_published_at && ` · dikirim ${formatDateTime(notulen.last_published_at)}`}
          </span>
        </div>
        {notulen.has_unsent_changes && (
          <p className="text-amber-700 font-medium pl-5">
            Ada perubahan yang belum dikirim ke peserta.
          </p>
        )}
      </div>

      <AlertDialog>
        <AlertDialogTrigger asChild>
          <button
            type="button"
            disabled={!notulen.has_unsent_changes || isResending}
            className="inline-flex items-center justify-center gap-1.5 shrink-0 rounded-xl border border-brand-200 bg-brand-50 px-4 py-2 text-xs font-semibold text-brand-700 transition hover:bg-brand-100 disabled:cursor-not-allowed disabled:opacity-45"
          >
            {isResending ? (
              <Loader2 size={13} className="animate-spin" />
            ) : (
              <Send size={13} />
            )}
            {isResending ? "Mengirim..." : "Kirim ulang notulen"}
          </button>
        </AlertDialogTrigger>
        <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
          <AlertDialogHeader>
            <AlertDialogTitle>Kirim ulang notulen</AlertDialogTitle>
            <AlertDialogDescription className="text-ink-600">
              Kirim versi {nextVersion} ke semua peserta? Email akan masuk ke thread notulen sebelumnya.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50">
              Batal
            </AlertDialogCancel>
            <AlertDialogAction
              onClick={handleResend}
              disabled={isResending}
              className="bg-brand-900 hover:bg-brand-800 text-white border-0 disabled:opacity-50"
            >
              Kirim ulang notulen
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
