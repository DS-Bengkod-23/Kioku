"use client";

import React, { useMemo, useState } from "react";
import { Clock, User, Search, Users } from "lucide-react";
import { cn } from "@/lib/utils";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";

interface TranscriptLine {
  timestamp: string;
  speakerId: string;
  speakerName: string;
  text: string;
}

interface TranscriptViewProps {
  lines: TranscriptLine[];
  onRenameSpeakers?: (renames: Record<string, string>) => Promise<void> | void;
  isRenaming?: boolean;
}

// Helper untuk menentukan warna badge berdasarkan Speaker ID
const getSpeakerStyle = (speakerId: string) => {
  switch (speakerId) {
    case "SPEAKER_00":
      return "bg-brand-50 text-brand-700 border-brand-200";
    case "SPEAKER_01":
      return "bg-brand-50 text-brand-700 border-brand-200";
    case "SPEAKER_02":
      return "bg-emerald-50 text-emerald-700 border-emerald-200";
    default:
      return "bg-ink-100 text-ink-600 border-ink-200";
  }
};

export default function TranscriptView({
  lines,
  onRenameSpeakers,
  isRenaming,
}: TranscriptViewProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [renameOpen, setRenameOpen] = useState(false);
  const [draftNames, setDraftNames] = useState<Record<string, string>>({});

  const uniqueSpeakers = useMemo(() => {
    const seen = new Set<string>();
    const list: string[] = [];
    for (const line of lines) {
      if (!seen.has(line.speakerName)) {
        seen.add(line.speakerName);
        list.push(line.speakerName);
      }
    }
    return list;
  }, [lines]);

  const handleOpenRename = () => {
    const initial: Record<string, string> = {};
    for (const speaker of uniqueSpeakers) {
      initial[speaker] = speaker;
    }
    setDraftNames(initial);
    setRenameOpen(true);
  };

  const hasEmptyName = uniqueSpeakers.some((s) => !(draftNames[s] ?? "").trim());
  const changedRenames = useMemo(() => {
    const renames: Record<string, string> = {};
    for (const speaker of uniqueSpeakers) {
      const next = (draftNames[speaker] ?? "").trim();
      if (next && next !== speaker) {
        renames[speaker] = next;
      }
    }
    return renames;
  }, [uniqueSpeakers, draftNames]);

  const handleSubmitRename = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!onRenameSpeakers || hasEmptyName) return;
    if (Object.keys(changedRenames).length === 0) {
      setRenameOpen(false);
      return;
    }
    try {
      await onRenameSpeakers(changedRenames);
      setRenameOpen(false);
    } catch {
      // Error toast ditangani pemanggil; dialog tetap terbuka agar input tidak hilang.
    }
  };

  // Fungsi untuk memfilter transkrip berdasarkan teks atau nama speaker
  const filteredLines = lines.filter(
    (line) =>
      line.text.toLowerCase().includes(searchQuery.toLowerCase()) ||
      line.speakerName.toLowerCase().includes(searchQuery.toLowerCase())
  );

  return (
    <div className="space-y-6 text-ink-700">
      {/* Bagian Atas: Judul & Search Bar */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3 border-b border-ink-200 pb-4">
        <h3 className="text-sm font-bold text-ink-900">Transkrip Rapat</h3>

        <div className="flex flex-col sm:flex-row sm:items-center gap-2">
          {onRenameSpeakers && uniqueSpeakers.length > 0 && (
            <button
              type="button"
              onClick={handleOpenRename}
              className="inline-flex items-center justify-center gap-1.5 px-3 py-1.5 rounded-lg border border-ink-200 bg-white text-xs font-semibold text-ink-600 hover:border-brand-300 hover:text-brand-700 transition shrink-0"
            >
              <Users size={13} /> Ganti nama speaker
            </button>
          )}

          {/* Search Input */}
          <div className="relative w-full sm:w-64">
            <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-ink-500" />
            <input
              type="text"
              placeholder="Cari dalam transkrip..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              className="w-full bg-white border border-ink-300 rounded-lg pl-9 pr-4 py-1.5 text-xs text-ink-900 placeholder-ink-400 focus:outline-none focus:border-brand-400 focus:ring-1 focus:ring-brand-400/20 transition"
            />
          </div>
        </div>
      </div>

      {/* Daftar Percakapan */}
      <div className="space-y-6 max-h-[400px] overflow-y-auto pr-2 custom-scrollbar">
        {filteredLines.length > 0 ? (
          filteredLines.map((line, idx) => (
            <div key={idx} className="flex gap-4 items-start group">
              {/* Timestamp */}
              <div className="flex items-center gap-1 text-ink-500 font-mono text-[11px] pt-1 shrink-0 w-16">
                <Clock size={11} />
                {line.timestamp}
              </div>

              {/* Konten Balon / Teks Percakapan */}
              <div className="space-y-1.5 flex-1">
                {/* Badge Speaker */}
                <div className={cn(
                  "inline-flex items-center gap-1 text-[10px] font-bold px-2 py-0.5 rounded border tracking-wide font-mono",
                  getSpeakerStyle(line.speakerId)
                )}>
                  <User size={10} />
                  {line.speakerName}
                </div>

                {/* Isi Teks */}
                <p className="text-xs text-ink-500 leading-relaxed font-normal group-hover:text-ink-700 transition">
                  {line.text}
                </p>
              </div>
            </div>
          ))
        ) : (
          <div className="text-center py-8 text-xs italic text-ink-500">
            Kata kunci &apos;{searchQuery}&apos; tidak ditemukan.
          </div>
        )}
      </div>

      {/* Dialog Ganti Nama Speaker */}
      <AlertDialog open={renameOpen} onOpenChange={setRenameOpen}>
        <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
          <form onSubmit={handleSubmitRename}>
            <AlertDialogHeader>
              <AlertDialogTitle>Ganti nama speaker</AlertDialogTitle>
              <AlertDialogDescription className="text-ink-500">
                Ubah label pembicara di transkrip. Nama baru tidak boleh kosong.
              </AlertDialogDescription>
            </AlertDialogHeader>

            <div className="my-4 space-y-3 max-h-64 overflow-y-auto pr-1">
              {uniqueSpeakers.map((speaker) => (
                <div key={speaker} className="flex items-center gap-3">
                  <span className="text-[11px] font-mono font-semibold text-ink-500 w-28 truncate shrink-0">
                    {speaker}
                  </span>
                  <input
                    type="text"
                    value={draftNames[speaker] ?? ""}
                    onChange={(e) =>
                      setDraftNames((prev) => ({ ...prev, [speaker]: e.target.value }))
                    }
                    maxLength={100}
                    placeholder="Nama pembicara..."
                    className="flex-1 text-xs px-3 py-2 rounded-lg border border-ink-300 bg-white text-ink-900 focus:outline-none focus:border-brand-500"
                    required
                  />
                </div>
              ))}
            </div>

            <AlertDialogFooter>
              <AlertDialogCancel
                type="button"
                className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50"
              >
                Batal
              </AlertDialogCancel>
              <button
                type="submit"
                disabled={hasEmptyName || isRenaming}
                className="inline-flex h-10 items-center justify-center rounded-md bg-brand-900 px-4 py-2 text-sm font-semibold text-white transition hover:bg-brand-800 disabled:opacity-50"
              >
                {isRenaming ? "Menyimpan..." : "Simpan"}
              </button>
            </AlertDialogFooter>
          </form>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
