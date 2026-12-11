"use client";

import React, { useState } from "react";
import { FileText, Sparkles, CheckCircle2, Tag, Pencil, Plus, Trash2, X } from "lucide-react";

interface SummaryData {
  executiveSummary: string;
  highlights: string[];
  topics?: string[];
}

interface SummaryCardProps {
  summary: SummaryData;
  onSave?: (data: { tldr: string; decisions: string[]; topics: string[] }) => Promise<void> | void;
  isSaving?: boolean;
}

export default function SummaryCard({ summary, onSave, isSaving }: SummaryCardProps) {
  const [isEditing, setIsEditing] = useState(false);
  const [tldr, setTldr] = useState(summary.executiveSummary);
  const [decisions, setDecisions] = useState<string[]>(summary.highlights ?? []);
  const [topics, setTopics] = useState<string[]>(summary.topics ?? []);
  const [newTopic, setNewTopic] = useState("");

  const startEditing = () => {
    setTldr(summary.executiveSummary);
    setDecisions(summary.highlights ?? []);
    setTopics(summary.topics ?? []);
    setNewTopic("");
    setIsEditing(true);
  };

  const handleCancel = () => {
    setIsEditing(false);
    setNewTopic("");
  };

  const handleSave = async () => {
    if (!onSave || !tldr.trim()) return;
    const cleanedDecisions = decisions.map((d) => d.trim()).filter(Boolean);
    const cleanedTopics = [
      ...topics.map((t) => t.trim()).filter(Boolean),
      ...(newTopic.trim() ? [newTopic.trim()] : []),
    ];
    try {
      await onSave({
        tldr: tldr.trim(),
        decisions: cleanedDecisions,
        topics: cleanedTopics,
      });
      setIsEditing(false);
      setNewTopic("");
    } catch {
      // Error toast ditangani oleh pemanggil; tetap di mode edit agar input tidak hilang.
    }
  };

  const handleAddTopic = () => {
    const trimmed = newTopic.trim();
    if (!trimmed) return;
    setTopics((prev) => [...prev, trimmed]);
    setNewTopic("");
  };

  if (isEditing) {
    return (
      <div className="space-y-6 text-ink-700">
        {/* Header */}
        <div className="flex items-center justify-between gap-2 border-b border-ink-200 pb-4">
          <div className="flex items-center gap-2">
            <Sparkles size={16} className="text-brand-600" />
            <h3 className="text-sm font-bold text-ink-900">Edit Ringkasan</h3>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleCancel}
              disabled={isSaving}
              className="px-3 py-1.5 rounded-lg border border-ink-200 bg-white text-xs font-semibold text-ink-600 hover:bg-ink-50 transition disabled:opacity-50"
            >
              Batal
            </button>
            <button
              type="button"
              onClick={handleSave}
              disabled={!tldr.trim() || isSaving}
              className="px-3 py-1.5 rounded-lg bg-brand-900 text-xs font-semibold text-white hover:bg-brand-800 transition disabled:opacity-50"
            >
              {isSaving ? "Menyimpan..." : "Simpan"}
            </button>
          </div>
        </div>

        {/* Topik */}
        <div className="space-y-2.5">
          <h4 className="text-xs font-bold text-ink-500 uppercase tracking-wider flex items-center gap-1.5">
            <Tag size={12} /> Topik yang Dibahas
          </h4>
          <div className="flex flex-wrap gap-2">
            {topics.map((topic, i) => (
              <span
                key={i}
                className="inline-flex items-center gap-1.5 text-[11px] pl-2.5 pr-1.5 py-1 rounded-full bg-brand-50 border border-ink-200 text-brand-700 font-medium"
              >
                <input
                  type="text"
                  value={topic}
                  onChange={(e) =>
                    setTopics((prev) => prev.map((t, idx) => (idx === i ? e.target.value : t)))
                  }
                  className="bg-transparent text-[11px] text-brand-700 font-medium focus:outline-none min-w-[48px] w-auto"
                  size={Math.max(topic.length, 6)}
                />
                <button
                  type="button"
                  onClick={() => setTopics((prev) => prev.filter((_, idx) => idx !== i))}
                  className="text-brand-500 hover:text-rose-600 transition"
                  aria-label="Hapus topik"
                >
                  <X size={11} />
                </button>
              </span>
            ))}
          </div>
          <div className="flex gap-2">
            <input
              type="text"
              value={newTopic}
              onChange={(e) => setNewTopic(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  handleAddTopic();
                }
              }}
              placeholder="Tambah topik..."
              className="flex-1 text-xs px-3 py-2 rounded-xl border border-ink-200 bg-white focus:outline-none focus:border-brand-400"
            />
            <button
              type="button"
              onClick={handleAddTopic}
              disabled={!newTopic.trim()}
              className="inline-flex items-center gap-1 px-3 py-2 rounded-xl border border-ink-200 bg-white text-xs font-semibold text-ink-600 hover:border-brand-300 hover:text-brand-700 transition disabled:opacity-40"
            >
              <Plus size={13} /> Tambah
            </button>
          </div>
        </div>

        {/* Ringkasan Eksekutif */}
        <div className="space-y-2">
          <h4 className="text-xs font-bold text-ink-500 uppercase tracking-wider flex items-center gap-1.5">
            <FileText size={12} /> Ringkasan Eksekutif
          </h4>
          <textarea
            rows={5}
            value={tldr}
            onChange={(e) => setTldr(e.target.value)}
            placeholder="Ringkasan eksekutif rapat..."
            className="w-full text-xs leading-relaxed text-ink-800 bg-white p-3.5 rounded-xl border border-ink-300 focus:outline-none focus:border-brand-500 focus:ring-1 focus:ring-brand-500/20 resize-y"
          />
          {!tldr.trim() && (
            <p className="text-[11px] text-rose-600">Ringkasan eksekutif tidak boleh kosong.</p>
          )}
        </div>

        {/* Keputusan Rapat */}
        <div className="space-y-2.5">
          <div className="flex items-center justify-between">
            <h4 className="text-xs font-bold text-ink-500 uppercase tracking-wider">
              Keputusan Rapat
            </h4>
            <button
              type="button"
              onClick={() => setDecisions((prev) => [...prev, ""])}
              className="inline-flex items-center gap-1 text-[11px] font-semibold text-brand-600 hover:text-brand-700 transition"
            >
              <Plus size={12} /> Tambah keputusan
            </button>
          </div>
          <div className="space-y-2">
            {decisions.map((point, index) => (
              <div key={index} className="flex items-center gap-2">
                <input
                  type="text"
                  value={point}
                  onChange={(e) =>
                    setDecisions((prev) =>
                      prev.map((item, idx) => (idx === index ? e.target.value : item))
                    )
                  }
                  placeholder="Tulis keputusan rapat..."
                  className="flex-1 text-xs px-3 py-2 rounded-xl border border-ink-200 bg-white text-ink-800 focus:outline-none focus:border-brand-400"
                />
                <button
                  type="button"
                  onClick={() => setDecisions((prev) => prev.filter((_, idx) => idx !== index))}
                  className="p-2 text-ink-400 hover:text-rose-600 transition"
                  aria-label="Hapus keputusan"
                >
                  <Trash2 size={14} />
                </button>
              </div>
            ))}
            {decisions.length === 0 && (
              <p className="text-xs italic text-ink-400">Belum ada keputusan rapat.</p>
            )}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-6 text-ink-700">
      {/* Header */}
      <div className="flex items-center justify-between gap-2 border-b border-ink-200 pb-4">
        <div className="flex items-center gap-2">
          <Sparkles size={16} className="text-brand-600" />
          <h3 className="text-sm font-bold text-ink-900">Ringkasan Otomatis AI</h3>
        </div>
        {onSave && (
          <button
            type="button"
            onClick={startEditing}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border border-ink-200 bg-white text-xs font-semibold text-ink-600 hover:border-brand-300 hover:text-brand-700 transition"
          >
            <Pencil size={12} /> Edit
          </button>
        )}
      </div>

      {/* Topics / Topik Dibahas */}
      {summary.topics && summary.topics.length > 0 && (
        <div className="space-y-2">
          <h4 className="text-xs font-bold text-ink-500 uppercase tracking-wider flex items-center gap-1.5">
            <Tag size={12} /> Topik yang Dibahas
          </h4>
          <div className="flex flex-wrap gap-2">
            {summary.topics.map((topic, i) => (
              <span
                key={i}
                className="text-[11px] px-2.5 py-1 rounded-full bg-brand-50 border border-ink-200 text-brand-700 font-medium"
              >
                {topic}
              </span>
            ))}
          </div>
        </div>
      )}

      {/* Ringkasan Eksekutif */}
      <div className="space-y-2">
        <h4 className="text-xs font-bold text-ink-500 uppercase tracking-wider flex items-center gap-1.5">
          <FileText size={12} /> Ringkasan Eksekutif
        </h4>
        <p className="text-xs leading-relaxed text-ink-700 bg-ink-50 p-4 rounded-xl border border-ink-200 whitespace-pre-line">
          {summary.executiveSummary}
        </p>
      </div>

      {/* Keputusan / Highlights */}
      {summary.highlights && summary.highlights.length > 0 && (
        <div className="space-y-3">
          <h4 className="text-xs font-bold text-ink-500 uppercase tracking-wider">
            Keputusan Rapat
          </h4>
          <div className="grid gap-2.5">
            {summary.highlights.map((point, index) => (
              <div
                key={index}
                className="flex items-start gap-3 p-3 bg-ink-50 rounded-xl border border-ink-200 hover:bg-ink-100 transition duration-200"
              >
                <CheckCircle2 size={14} className="text-emerald-400 mt-0.5 shrink-0" />
                <p className="text-xs text-ink-700 leading-normal">{point}</p>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
