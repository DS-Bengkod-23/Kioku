import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  updateSummary,
  renameSpeakers,
  publishNotulen,
  resendNotulen,
} from "@/lib/api";

export function useUpdateSummary(meetingId: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (data: { tldr?: string; decisions?: string[]; topics?: string[] }) =>
      updateSummary(meetingId, data),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["meeting", meetingId] });
    },
  });
}

export function useRenameSpeakers(meetingId: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (renames: Record<string, string>) => renameSpeakers(meetingId, renames),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["meeting", meetingId] });
    },
  });
}

export function usePublishNotulen(meetingId: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => publishNotulen(meetingId),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["meeting", meetingId] });
      queryClient.invalidateQueries({ queryKey: ["meetings"] });
    },
  });
}

export function useResendNotulen(meetingId: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => resendNotulen(meetingId),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["meeting", meetingId] });
      queryClient.invalidateQueries({ queryKey: ["meetings"] });
    },
  });
}
