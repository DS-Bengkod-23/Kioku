"use client";

import React, { useState } from "react";
import { CheckCircle2, Square, Users, Clock, Plus, Pencil, Trash2, AlertTriangle, Check, X } from "lucide-react";
import { cn } from "@/lib/utils";
import DatePicker, { formatShortDate } from "./DatePicker";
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

interface ActionItem {
  id: string | number;
  task: string;
  assignee: string;
  assigneeId?: string | null;
  dueDate?: string;
  status: "Aktif" | "Terlambat" | "Selesai";
  priority: "Tinggi" | "Sedang" | "Rendah";
  needsReview?: boolean;
  aiAssigneeText?: string | null;
  aiDueDateText?: string | null;
}

interface ActionItemListProps {
  items: ActionItem[];
  onToggle: (id: string | number) => void;
  participants?: { id: string; name: string }[];
  onAssign?: (id: string | number, assigneeId: string) => void;
  onAdd?: (data: { task: string; assigneeParticipantId: string | null; dueDate: string | null }) => void;
  onSetDueDate?: (id: string | number, dueDate: string | null) => void;
  onEditTask?: (id: string | number, task: string) => Promise<void> | void;
  onDelete?: (id: string | number) => Promise<void> | void;
  onDismissReview?: (id: string | number) => Promise<void> | void;
}

const PRIORITY_STYLE = {
  Tinggi: "bg-red-50 text-red-700 border-red-200",
  Sedang: "bg-brand-50 text-brand-700 border-brand-200",
  Rendah: "bg-ink-50 text-ink-500 border-ink-200",
};

export default function ActionItemList({
  items,
  onToggle,
  participants,
  onAssign,
  onAdd,
  onSetDueDate,
  onEditTask,
  onDelete,
  onDismissReview,
}: ActionItemListProps) {
  const [showForm, setShowForm] = useState(false);
  const [newTask, setNewTask] = useState("");
  const [newAssignee, setNewAssignee] = useState("");
  const [newDueDate, setNewDueDate] = useState("");
  const [editingId, setEditingId] = useState<string | number | null>(null);
  const [editingText, setEditingText] = useState("");

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!newTask.trim() || !onAdd) return;
    onAdd({
      task: newTask.trim(),
      assigneeParticipantId: newAssignee || null,
      dueDate: newDueDate || null,
    });
    setNewTask("");
    setNewAssignee("");
    setNewDueDate("");
    setShowForm(false);
  };

  const handleStartEdit = (item: ActionItem) => {
    setEditingId(item.id);
    setEditingText(item.task);
  };

  const handleSaveEdit = async (id: string | number) => {
    const trimmed = editingText.trim();
    if (!trimmed || !onEditTask) return;
    try {
      await onEditTask(id, trimmed);
      setEditingId(null);
      setEditingText("");
    } catch {
      // Tetap di mode edit kalau gagal menyimpan.
    }
  };

  return (
    <div className="space-y-2.5">
      {items.map((item) => {
        const isEditingThis = editingId === item.id;
        return (
          <div
            key={item.id}
            className={cn(
              "flex items-start gap-3.5 p-4 border rounded-xl transition bg-white",
              item.needsReview ? "border-amber-200 bg-amber-50/30" : "border-ink-200",
              item.status === "Selesai" ? "bg-ink-50 opacity-50" : "hover:border-ink-300"
            )}
          >
            <button
              type="button"
              onClick={() => onToggle(item.id)}
              className="shrink-0 mt-0.5 cursor-pointer"
              title={item.status === "Selesai" ? "Tandai belum selesai" : "Tandai selesai"}
            >
              {item.status === "Selesai" ? (
                <CheckCircle2 className="text-emerald-400" size={18} />
              ) : (
                <Square
                  className={cn(
                    "transition",
                    item.status === "Terlambat" ? "text-rose-400/40 hover:text-rose-500" : "text-brand-600/40 hover:text-brand-600"
                  )}
                  size={18}
                />
              )}
            </button>

            <div className="flex-1 min-w-0">
              {isEditingThis ? (
                <div className="flex items-center gap-1.5">
                  <input
                    type="text"
                    value={editingText}
                    onChange={(e) => setEditingText(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        handleSaveEdit(item.id);
                      } else if (e.key === "Escape") {
                        setEditingId(null);
                      }
                    }}
                    className="flex-1 text-xs px-2.5 py-1.5 rounded-lg border border-brand-400 bg-white text-ink-900 focus:outline-none focus:ring-1 focus:ring-brand-400/30"
                    autoFocus
                  />
                  <button
                    type="button"
                    onClick={() => handleSaveEdit(item.id)}
                    disabled={!editingText.trim()}
                    className="p-1.5 rounded-lg bg-brand-900 text-white hover:bg-brand-800 disabled:opacity-40 transition"
                    title="Simpan"
                  >
                    <Check size={12} />
                  </button>
                  <button
                    type="button"
                    onClick={() => setEditingId(null)}
                    className="p-1.5 rounded-lg border border-ink-200 bg-white text-ink-500 hover:text-ink-800 transition"
                    title="Batal"
                  >
                    <X size={12} />
                  </button>
                </div>
              ) : (
                <p className={cn("text-xs font-semibold text-ink-900 break-words", item.status === "Selesai" && "line-through text-ink-500")}>
                  {item.task}
                </p>
              )}

              <div className="flex flex-wrap items-center gap-3.5 mt-2 text-sm text-ink-500">
                {onAssign ? (
                  <span className="flex items-center gap-1.5" onClick={(e) => e.stopPropagation()}>
                    <Users size={15} />
                    <select
                      value={item.assigneeId ?? ""}
                      onChange={(e) => onAssign(item.id, e.target.value)}
                      className="bg-transparent text-sm text-ink-500 border-none focus:outline-none cursor-pointer"
                    >
                      <option value="">Belum di-assign</option>
                      {participants?.map((p) => (
                        <option key={p.id} value={p.id}>{p.name}</option>
                      ))}
                    </select>
                  </span>
                ) : (
                  <span className="flex items-center gap-1.5"><Users size={15} /> {item.assignee}</span>
                )}
                {onSetDueDate ? (
                  <DatePicker
                    value={item.dueDate ?? null}
                    onChange={(date) => onSetDueDate(item.id, date)}
                    variant="badge"
                  />
                ) : item.dueDate ? (
                  <span className="flex items-center gap-1.5 text-ink-500">
                    <Clock size={15} /> {formatShortDate(item.dueDate)}
                  </span>
                ) : null}
              </div>

              {item.needsReview && (
                <div className="mt-2.5 flex flex-wrap items-center gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-[11px] text-amber-800">
                  <span className="inline-flex items-center gap-1 font-bold text-amber-700">
                    <AlertTriangle size={11} /> Perlu dicek
                  </span>
                  {item.aiAssigneeText && (
                    <span>AI menyebut: <strong className="font-semibold">{item.aiAssigneeText}</strong></span>
                  )}
                  {item.aiDueDateText && (
                    <span>Tenggat dari AI: <strong className="font-semibold">{item.aiDueDateText}</strong></span>
                  )}
                  {onDismissReview && (
                    <button
                      type="button"
                      onClick={() => onDismissReview(item.id)}
                      className="ml-auto text-[11px] font-semibold text-amber-800 underline hover:text-amber-950 transition"
                    >
                      Tandai sudah dicek
                    </button>
                  )}
                </div>
              )}
            </div>

            <div className="flex items-center gap-1.5 shrink-0">
              {item.status === "Terlambat" && (
                <span className="text-[9px] font-bold px-1.5 py-0.5 bg-rose-50 border border-rose-200 text-rose-600 rounded">
                  Terlambat
                </span>
              )}
              <span className={cn("text-[9px] font-bold px-2 py-0.5 rounded border", PRIORITY_STYLE[item.priority])}>
                {item.priority}
              </span>
              {onEditTask && !isEditingThis && (
                <button
                  type="button"
                  onClick={() => handleStartEdit(item)}
                  className="p-1 text-ink-400 hover:text-brand-600 transition"
                  title="Edit tugas"
                >
                  <Pencil size={13} />
                </button>
              )}
              {onDelete && (
                <AlertDialog>
                  <AlertDialogTrigger asChild>
                    <button
                      type="button"
                      className="p-1 text-ink-400 hover:text-rose-600 transition"
                      title="Hapus action item"
                    >
                      <Trash2 size={13} />
                    </button>
                  </AlertDialogTrigger>
                  <AlertDialogContent className="bg-white border border-ink-200 text-ink-900">
                    <AlertDialogHeader>
                      <AlertDialogTitle>Hapus action item ini?</AlertDialogTitle>
                      <AlertDialogDescription className="text-ink-500">
                        Action item &quot;{item.task}&quot; akan dihapus permanen.
                      </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                      <AlertDialogCancel className="bg-transparent border border-ink-200 text-ink-700 hover:bg-ink-50">
                        Batal
                      </AlertDialogCancel>
                      <AlertDialogAction
                        onClick={() => onDelete(item.id)}
                        className="bg-rose-600 hover:bg-rose-500 text-white border-0"
                      >
                        Hapus
                      </AlertDialogAction>
                    </AlertDialogFooter>
                  </AlertDialogContent>
                </AlertDialog>
              )}
            </div>
          </div>
        );
      })}

      {/* Form tambah manual */}
      {onAdd && (
        showForm ? (
          <form
            onSubmit={handleSubmit}
            onClick={(e) => e.stopPropagation()}
            className="border border-brand-200 bg-brand-50/40 rounded-xl p-4 space-y-3"
          >
            <input
              type="text"
              placeholder="Nama tugas..."
              value={newTask}
              onChange={(e) => setNewTask(e.target.value)}
              className="w-full text-xs px-3 py-2 rounded-lg border border-ink-200 bg-white focus:outline-none focus:border-brand-400"
              autoFocus
              required
            />
            <div className="flex gap-2">
              {participants && participants.length > 0 && (
                <select
                  value={newAssignee}
                  onChange={(e) => setNewAssignee(e.target.value)}
                  className="flex-1 text-xs px-3 py-2 rounded-lg border border-ink-200 bg-white focus:outline-none focus:border-brand-400 text-ink-600"
                >
                  <option value="">Assign ke... (opsional)</option>
                  {participants.map((p) => (
                    <option key={p.id} value={p.id}>{p.name}</option>
                  ))}
                </select>
              )}
              <DatePicker value={newDueDate || null} onChange={(date) => setNewDueDate(date ?? "")} variant="field" />
            </div>
            <div className="flex gap-2 justify-end">
              <button
                type="button"
                onClick={() => { setShowForm(false); setNewTask(""); setNewAssignee(""); setNewDueDate(""); }}
                className="flex items-center gap-1 text-[11px] text-ink-500 hover:text-ink-700 px-3 py-1.5 rounded-lg border border-ink-200 bg-white transition"
              >
                 Batal
              </button>
              <button
                type="submit"
                disabled={!newTask.trim()}
                className="flex items-center gap-1 text-[11px] text-white bg-brand-900 hover:bg-brand-800 px-3 py-1.5 rounded-lg transition disabled:opacity-50"
              >
                 Tambah
              </button>
            </div>
          </form>
        ) : (
          <button
            onClick={() => setShowForm(true)}
            className="w-full flex items-center justify-center gap-1.5 text-[11px] text-ink-400 hover:text-brand-600 hover:border-brand-300 border border-dashed border-ink-200 rounded-xl py-3 transition"
          >
            <Plus size={13} /> Tambah action item manual
          </button>
        )
      )}
    </div>
  );
}
