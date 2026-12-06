-- Baseline skema PostgreSQL Kioku (setara Alembic head b0c1d2e3f4a5: 15 enum, 15 tabel).
-- Ditulis idempoten supaya aman dijalankan baik pada database baru (`make down-v`, `<db>_test`)
-- maupun database lokal yang sebelumnya dibuat lewat Alembic.

DO $$ BEGIN
    CREATE TYPE public.actionitemsource AS ENUM ('ai', 'manual');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.actionitemstatus AS ENUM ('open', 'done');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.attendancemethod AS ENUM ('manual', 'link');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.attendancestatus AS ENUM ('pending', 'hadir', 'tidak_hadir');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.auditaction AS ENUM (
        'suspend_user',
        'unsuspend_user',
        'promote_user',
        'demote_user',
        'reset_password',
        'request_meeting_access',
        'delete_meeting',
        'delete_recording'
    );
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.authprovider AS ENUM ('local', 'google');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.emailstatus AS ENUM ('sent', 'failed');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.emailtype AS ENUM ('invitation', 'distribution');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.meetingstatus AS ENUM ('scheduled', 'completed', 'cancelled');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.notulenstatus AS ENUM ('draft', 'published');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.notulenversionkind AS ENUM ('ai', 'published');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.participantrole AS ENUM ('organizer', 'peserta');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.processingstatus AS ENUM (
        'queued',
        'transcribing',
        'diarizing',
        'extracting',
        'sending_email',
        'completed',
        'failed'
    );
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.rsvpstatus AS ENUM ('pending', 'akan_hadir', 'tidak_hadir');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.userrole AS ENUM ('user', 'admin', 'superadmin');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

CREATE TABLE IF NOT EXISTS public.users (
    id uuid NOT NULL,
    email character varying(255) NOT NULL,
    name character varying(255) NOT NULL,
    password_hash character varying(255),
    created_at timestamp with time zone NOT NULL,
    job_title character varying(255),
    department character varying(255),
    bio text,
    auth_provider public.authprovider NOT NULL DEFAULT 'local'::public.authprovider,
    google_sub character varying(255),
    role public.userrole NOT NULL DEFAULT 'user'::public.userrole,
    suspended_at timestamp with time zone,
    avatar_object_key character varying(500),
    email_verified_at timestamp with time zone,
    pending_email character varying(255),
    CONSTRAINT users_pkey PRIMARY KEY (id),
    CONSTRAINT users_email_key UNIQUE (email),
    CONSTRAINT uq_users_google_sub UNIQUE (google_sub)
);

CREATE INDEX IF NOT EXISTS ix_users_email ON public.users USING btree (email);

CREATE TABLE IF NOT EXISTS public.meetings (
    id uuid NOT NULL,
    organizer_id uuid NOT NULL,
    title character varying(500) NOT NULL,
    scheduled_at timestamp with time zone NOT NULL,
    location character varying(500),
    description text,
    agenda_text text,
    status public.meetingstatus NOT NULL,
    created_at timestamp with time zone NOT NULL,
    attendance_locked boolean NOT NULL DEFAULT false,
    duration_minutes integer NOT NULL DEFAULT 60,
    location_building character varying(200),
    location_room character varying(200),
    location_city character varying(200),
    deleted_at timestamp with time zone,
    deleted_by_admin_id uuid,
    notulen_status public.notulenstatus,
    notulen_edited_at timestamp with time zone,
    CONSTRAINT meetings_pkey PRIMARY KEY (id),
    CONSTRAINT meetings_organizer_id_fkey FOREIGN KEY (organizer_id) REFERENCES public.users(id) ON DELETE CASCADE,
    CONSTRAINT meetings_deleted_by_admin_id_fkey FOREIGN KEY (deleted_by_admin_id) REFERENCES public.users(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS public.meeting_participants (
    id uuid NOT NULL,
    meeting_id uuid NOT NULL,
    user_id uuid,
    email character varying(255) NOT NULL,
    role public.participantrole NOT NULL,
    rsvp_status public.rsvpstatus NOT NULL DEFAULT 'pending'::public.rsvpstatus,
    rsvp_reason text,
    CONSTRAINT meeting_participants_pkey PRIMARY KEY (id),
    CONSTRAINT meeting_participants_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE,
    CONSTRAINT meeting_participants_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS public.invitations (
    id uuid NOT NULL,
    participant_id uuid NOT NULL,
    token character varying(255) NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    used_at timestamp with time zone,
    CONSTRAINT invitations_pkey PRIMARY KEY (id),
    CONSTRAINT invitations_token_key UNIQUE (token),
    CONSTRAINT invitations_participant_id_fkey FOREIGN KEY (participant_id) REFERENCES public.meeting_participants(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS ix_invitations_token ON public.invitations USING btree (token);

CREATE TABLE IF NOT EXISTS public.attendances (
    id uuid NOT NULL,
    participant_id uuid NOT NULL,
    status public.attendancestatus NOT NULL,
    checked_in_at timestamp with time zone,
    method public.attendancemethod,
    CONSTRAINT attendances_pkey PRIMARY KEY (id),
    CONSTRAINT attendances_participant_id_key UNIQUE (participant_id),
    CONSTRAINT attendances_participant_id_fkey FOREIGN KEY (participant_id) REFERENCES public.meeting_participants(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS public.recordings (
    id uuid NOT NULL,
    meeting_id uuid NOT NULL,
    file_url character varying(1000) NOT NULL,
    duration double precision,
    size bigint NOT NULL,
    uploaded_at timestamp with time zone NOT NULL,
    processing_status public.processingstatus NOT NULL,
    processing_steps jsonb,
    error_message text,
    deleted_at timestamp with time zone,
    deleted_by_admin_id uuid,
    pipeline_attempts integer NOT NULL DEFAULT 0,
    pipeline_next_attempt_at timestamp with time zone,
    pipeline_locked_until timestamp with time zone,
    pipeline_givebacks integer NOT NULL DEFAULT 0,
    audio_deleted_at timestamp with time zone,
    CONSTRAINT recordings_pkey PRIMARY KEY (id),
    CONSTRAINT recordings_meeting_id_key UNIQUE (meeting_id),
    CONSTRAINT recordings_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE,
    CONSTRAINT recordings_deleted_by_admin_id_fkey FOREIGN KEY (deleted_by_admin_id) REFERENCES public.users(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS public.recording_sessions (
    id uuid NOT NULL,
    meeting_id uuid NOT NULL,
    user_id uuid NOT NULL,
    mime_type character varying(100) NOT NULL,
    status character varying(20) NOT NULL DEFAULT 'recording'::character varying,
    chunk_count integer NOT NULL DEFAULT 0,
    last_activity_at timestamp with time zone NOT NULL DEFAULT now(),
    error_message text,
    created_at timestamp with time zone NOT NULL DEFAULT now(),
    finished_at timestamp with time zone,
    finalize_locked_until timestamp with time zone,
    finalize_claim uuid,
    CONSTRAINT recording_sessions_pkey PRIMARY KEY (id),
    CONSTRAINT recording_sessions_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE,
    CONSTRAINT recording_sessions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_recording_sessions_active_per_meeting
    ON public.recording_sessions USING btree (meeting_id)
    WHERE ((status)::text = ANY ((ARRAY['recording'::character varying, 'finalizing'::character varying])::text[]));

CREATE TABLE IF NOT EXISTS public.transcripts (
    id uuid NOT NULL,
    meeting_id uuid NOT NULL,
    segments jsonb NOT NULL,
    CONSTRAINT transcripts_pkey PRIMARY KEY (id),
    CONSTRAINT transcripts_meeting_id_key UNIQUE (meeting_id),
    CONSTRAINT transcripts_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS public.summaries (
    id uuid NOT NULL,
    meeting_id uuid NOT NULL,
    tldr text NOT NULL,
    decisions jsonb NOT NULL,
    topics jsonb NOT NULL,
    CONSTRAINT summaries_pkey PRIMARY KEY (id),
    CONSTRAINT summaries_meeting_id_key UNIQUE (meeting_id),
    CONSTRAINT summaries_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS public.action_items (
    id uuid NOT NULL,
    meeting_id uuid NOT NULL,
    task text NOT NULL,
    assignee_participant_id uuid,
    due_date date,
    status public.actionitemstatus NOT NULL,
    source public.actionitemsource NOT NULL DEFAULT 'ai'::public.actionitemsource,
    reminder_sent_at timestamp with time zone,
    ai_assignee_text text,
    ai_due_date_text text,
    CONSTRAINT action_items_pkey PRIMARY KEY (id),
    CONSTRAINT action_items_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE,
    CONSTRAINT action_items_assignee_participant_id_fkey FOREIGN KEY (assignee_participant_id) REFERENCES public.meeting_participants(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS public.notulen_versions (
    id uuid NOT NULL,
    meeting_id uuid NOT NULL,
    kind public.notulenversionkind NOT NULL,
    version integer,
    content jsonb NOT NULL,
    created_by uuid,
    created_at timestamp with time zone NOT NULL,
    CONSTRAINT notulen_versions_pkey PRIMARY KEY (id),
    CONSTRAINT uq_notulen_versions_meeting_version UNIQUE (meeting_id, version),
    CONSTRAINT notulen_versions_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE,
    CONSTRAINT notulen_versions_created_by_fkey FOREIGN KEY (created_by) REFERENCES public.users(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS ix_notulen_versions_meeting_id ON public.notulen_versions USING btree (meeting_id);

CREATE TABLE IF NOT EXISTS public.email_logs (
    id uuid NOT NULL,
    recipient character varying(255) NOT NULL,
    type public.emailtype NOT NULL,
    meeting_id uuid NOT NULL,
    sent_at timestamp with time zone NOT NULL,
    status public.emailstatus NOT NULL,
    CONSTRAINT email_logs_pkey PRIMARY KEY (id),
    CONSTRAINT email_logs_meeting_id_fkey FOREIGN KEY (meeting_id) REFERENCES public.meetings(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS public.audit_logs (
    id uuid NOT NULL,
    actor_id uuid,
    action public.auditaction NOT NULL,
    target_type character varying(50) NOT NULL,
    target_id uuid NOT NULL,
    reason text,
    created_at timestamp with time zone NOT NULL DEFAULT now(),
    CONSTRAINT audit_logs_pkey PRIMARY KEY (id),
    CONSTRAINT audit_logs_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.users(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS public.google_calendar_credentials (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    access_token text,
    refresh_token text,
    token_expiry timestamp with time zone,
    connected boolean NOT NULL DEFAULT true,
    created_at timestamp with time zone NOT NULL DEFAULT now(),
    updated_at timestamp with time zone NOT NULL DEFAULT now(),
    CONSTRAINT google_calendar_credentials_pkey PRIMARY KEY (id),
    CONSTRAINT google_calendar_credentials_user_id_key UNIQUE (user_id),
    CONSTRAINT google_calendar_credentials_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS public.calendar_sync_events (
    id uuid NOT NULL,
    meeting_participant_id uuid NOT NULL,
    google_event_id character varying(255) NOT NULL,
    created_at timestamp with time zone NOT NULL DEFAULT now(),
    CONSTRAINT calendar_sync_events_pkey PRIMARY KEY (id),
    CONSTRAINT calendar_sync_events_meeting_participant_id_key UNIQUE (meeting_participant_id),
    CONSTRAINT calendar_sync_events_meeting_participant_id_fkey FOREIGN KEY (meeting_participant_id) REFERENCES public.meeting_participants(id) ON DELETE CASCADE
);

DROP TABLE IF EXISTS public.alembic_version;
