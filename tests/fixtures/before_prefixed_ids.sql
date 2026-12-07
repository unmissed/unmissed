-- The schema as it was before IDs became prefixed UUIDs, from main at 485f802, with data like a
-- team's. Used by tests/upgrade.rs. Statements end with a semicolon at the end of a line.

CREATE TABLE alerts (
    id bigint NOT NULL,
    kind character varying(10) NOT NULL,
    target text NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);

CREATE SEQUENCE alerts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE alerts_id_seq OWNED BY alerts.id;

CREATE TABLE api_tokens (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    name character varying(255) NOT NULL,
    token_hash character varying(64) NOT NULL,
    last_used_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);

CREATE SEQUENCE api_tokens_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE api_tokens_id_seq OWNED BY api_tokens.id;

CREATE TABLE audit_entries (
    id bigint NOT NULL,
    actor_id bigint,
    actor_email character varying(255),
    via character varying(20) NOT NULL,
    via_id bigint,
    via_name character varying(255),
    action character varying(50) NOT NULL,
    subject_id bigint,
    subject_name text,
    changes jsonb DEFAULT '[]'::jsonb NOT NULL,
    details jsonb DEFAULT '{}'::jsonb NOT NULL,
    created_at timestamp(6) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    over_mcp boolean DEFAULT false NOT NULL
);

CREATE SEQUENCE audit_entries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE audit_entries_id_seq OWNED BY audit_entries.id;

CREATE TABLE connections (
    id bigint NOT NULL,
    source_id bigint NOT NULL,
    destination_id bigint NOT NULL,
    filter_on character varying(10),
    filter_field character varying(200),
    filter_values text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);

CREATE SEQUENCE connections_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE connections_id_seq OWNED BY connections.id;

CREATE TABLE deliveries (
    id bigint NOT NULL,
    webhook_id bigint NOT NULL,
    status character varying(20) NOT NULL,
    attempts_count integer DEFAULT 0 NOT NULL,
    next_attempt_at timestamp(6) without time zone NOT NULL,
    locked_until timestamp(6) without time zone,
    delivered_at timestamp(6) without time zone,
    last_status_code integer,
    last_error text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    destination_id bigint NOT NULL
);

CREATE SEQUENCE deliveries_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE deliveries_id_seq OWNED BY deliveries.id;

CREATE TABLE delivery_attempts (
    id bigint NOT NULL,
    delivery_id bigint NOT NULL,
    number integer NOT NULL,
    url text NOT NULL,
    status_code integer,
    error text,
    response_body text,
    duration_ms integer NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);

CREATE SEQUENCE delivery_attempts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE delivery_attempts_id_seq OWNED BY delivery_attempts.id;

CREATE TABLE destinations (
    id bigint NOT NULL,
    url text NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    rate_limit integer,
    rate_limit_per character varying(10),
    alerted_at timestamp(6) without time zone,
    last_delivered_at timestamp(6) without time zone,
    recovered_at timestamp(6) without time zone
);

CREATE SEQUENCE destinations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE destinations_id_seq OWNED BY destinations.id;

CREATE TABLE invites (
    id bigint NOT NULL,
    email character varying(255) NOT NULL,
    token_hash character varying(64) NOT NULL,
    expires_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    role character varying(10) DEFAULT 'member'::character varying NOT NULL,
    emailed_at timestamp(6) without time zone
);

CREATE SEQUENCE invites_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE invites_id_seq OWNED BY invites.id;

CREATE TABLE metric_counts (
    metric character varying(64) NOT NULL,
    subject_id bigint NOT NULL,
    label character varying(20) NOT NULL,
    value bigint DEFAULT 0 NOT NULL
);

CREATE TABLE oauth_codes (
    id bigint NOT NULL,
    grant_id bigint NOT NULL,
    code_hash character varying(64) NOT NULL,
    code_challenge character varying(43) NOT NULL,
    redirect_uri text NOT NULL,
    expires_at timestamp(6) without time zone NOT NULL,
    used_at timestamp(6) without time zone
);

CREATE SEQUENCE oauth_codes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE oauth_codes_id_seq OWNED BY oauth_codes.id;

CREATE TABLE oauth_grants (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    client_id text NOT NULL,
    client_name character varying(255) NOT NULL,
    redirect_host character varying(255) NOT NULL,
    scope character varying(10) NOT NULL,
    resource character varying(255) NOT NULL,
    last_used_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);

CREATE SEQUENCE oauth_grants_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE oauth_grants_id_seq OWNED BY oauth_grants.id;

CREATE TABLE oauth_tokens (
    id bigint NOT NULL,
    grant_id bigint NOT NULL,
    kind character varying(10) NOT NULL,
    token_hash character varying(64) NOT NULL,
    expires_at timestamp(6) without time zone NOT NULL,
    used_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

CREATE SEQUENCE oauth_tokens_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE oauth_tokens_id_seq OWNED BY oauth_tokens.id;

CREATE TABLE sessions (
    id character varying(255) NOT NULL,
    user_id bigint,
    ip_address character varying(45),
    user_agent text,
    payload text NOT NULL,
    last_activity timestamp(6) without time zone NOT NULL
);

CREATE TABLE sources (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    token character varying(64) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    signature_scheme character varying(30),
    signing_secret text,
    signature_header character varying(100),
    dedupe_by character varying(10),
    dedupe_on character varying(10),
    dedupe_field character varying(200),
    retention_days integer
);

CREATE SEQUENCE sources_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE sources_id_seq OWNED BY sources.id;

CREATE TABLE users (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    email character varying(255) NOT NULL,
    email_verified_at timestamp(6) without time zone,
    password character varying(255) NOT NULL,
    remember_token character varying(100),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    role character varying(10) DEFAULT 'member'::character varying NOT NULL
);

CREATE SEQUENCE users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE users_id_seq OWNED BY users.id;

CREATE TABLE webhooks (
    id bigint NOT NULL,
    source_id bigint NOT NULL,
    method character varying(10) NOT NULL,
    headers jsonb NOT NULL,
    body bytea NOT NULL,
    content_type character varying(255),
    size bigint NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    rejection text,
    dedupe_key character varying(64),
    duplicate_of bigint,
    event_type character varying(80)
);

CREATE SEQUENCE webhooks_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE webhooks_id_seq OWNED BY webhooks.id;

ALTER TABLE ONLY alerts ALTER COLUMN id SET DEFAULT nextval('alerts_id_seq'::regclass);

ALTER TABLE ONLY api_tokens ALTER COLUMN id SET DEFAULT nextval('api_tokens_id_seq'::regclass);

ALTER TABLE ONLY audit_entries ALTER COLUMN id SET DEFAULT nextval('audit_entries_id_seq'::regclass);

ALTER TABLE ONLY connections ALTER COLUMN id SET DEFAULT nextval('connections_id_seq'::regclass);

ALTER TABLE ONLY deliveries ALTER COLUMN id SET DEFAULT nextval('deliveries_id_seq'::regclass);

ALTER TABLE ONLY delivery_attempts ALTER COLUMN id SET DEFAULT nextval('delivery_attempts_id_seq'::regclass);

ALTER TABLE ONLY destinations ALTER COLUMN id SET DEFAULT nextval('destinations_id_seq'::regclass);

ALTER TABLE ONLY invites ALTER COLUMN id SET DEFAULT nextval('invites_id_seq'::regclass);

ALTER TABLE ONLY oauth_codes ALTER COLUMN id SET DEFAULT nextval('oauth_codes_id_seq'::regclass);

ALTER TABLE ONLY oauth_grants ALTER COLUMN id SET DEFAULT nextval('oauth_grants_id_seq'::regclass);

ALTER TABLE ONLY oauth_tokens ALTER COLUMN id SET DEFAULT nextval('oauth_tokens_id_seq'::regclass);

ALTER TABLE ONLY sources ALTER COLUMN id SET DEFAULT nextval('sources_id_seq'::regclass);

ALTER TABLE ONLY users ALTER COLUMN id SET DEFAULT nextval('users_id_seq'::regclass);

ALTER TABLE ONLY webhooks ALTER COLUMN id SET DEFAULT nextval('webhooks_id_seq'::regclass);

ALTER TABLE ONLY alerts
    ADD CONSTRAINT alerts_pkey PRIMARY KEY (id);

ALTER TABLE ONLY api_tokens
    ADD CONSTRAINT api_tokens_pkey PRIMARY KEY (id);

ALTER TABLE ONLY api_tokens
    ADD CONSTRAINT api_tokens_token_hash_unique UNIQUE (token_hash);

ALTER TABLE ONLY audit_entries
    ADD CONSTRAINT audit_entries_pkey PRIMARY KEY (id);

ALTER TABLE ONLY connections
    ADD CONSTRAINT connections_pkey PRIMARY KEY (id);

ALTER TABLE ONLY connections
    ADD CONSTRAINT connections_source_id_destination_id_unique UNIQUE (source_id, destination_id);

ALTER TABLE ONLY deliveries
    ADD CONSTRAINT deliveries_pkey PRIMARY KEY (id);

ALTER TABLE ONLY delivery_attempts
    ADD CONSTRAINT delivery_attempts_pkey PRIMARY KEY (id);

ALTER TABLE ONLY destinations
    ADD CONSTRAINT destinations_pkey PRIMARY KEY (id);

ALTER TABLE ONLY invites
    ADD CONSTRAINT invites_pkey PRIMARY KEY (id);

ALTER TABLE ONLY invites
    ADD CONSTRAINT invites_token_hash_unique UNIQUE (token_hash);

ALTER TABLE ONLY metric_counts
    ADD CONSTRAINT metric_counts_pkey PRIMARY KEY (metric, subject_id, label);

ALTER TABLE ONLY oauth_codes
    ADD CONSTRAINT oauth_codes_code_hash_unique UNIQUE (code_hash);

ALTER TABLE ONLY oauth_codes
    ADD CONSTRAINT oauth_codes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY oauth_grants
    ADD CONSTRAINT oauth_grants_pkey PRIMARY KEY (id);

ALTER TABLE ONLY oauth_tokens
    ADD CONSTRAINT oauth_tokens_pkey PRIMARY KEY (id);

ALTER TABLE ONLY oauth_tokens
    ADD CONSTRAINT oauth_tokens_token_hash_unique UNIQUE (token_hash);

ALTER TABLE ONLY sessions
    ADD CONSTRAINT sessions_pkey PRIMARY KEY (id);

ALTER TABLE ONLY sources
    ADD CONSTRAINT sources_pkey PRIMARY KEY (id);

ALTER TABLE ONLY sources
    ADD CONSTRAINT sources_token_unique UNIQUE (token);

ALTER TABLE ONLY users
    ADD CONSTRAINT users_email_unique UNIQUE (email);

ALTER TABLE ONLY users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);

ALTER TABLE ONLY webhooks
    ADD CONSTRAINT webhooks_pkey PRIMARY KEY (id);

CREATE INDEX audit_entries_action_id_index ON audit_entries USING btree (action, id);

CREATE INDEX audit_entries_actor_id_id_index ON audit_entries USING btree (actor_id, id);

CREATE INDEX audit_entries_created_at_index ON audit_entries USING btree (created_at);

CREATE INDEX connections_destination_id_index ON connections USING btree (destination_id);

CREATE INDEX deliveries_destination_id_id_index ON deliveries USING btree (destination_id, id);

CREATE INDEX deliveries_destination_id_index ON deliveries USING btree (destination_id);

CREATE UNIQUE INDEX deliveries_one_unfinished_unique ON deliveries USING btree (webhook_id, destination_id) WHERE ((status)::text = ANY ((ARRAY['pending'::character varying, 'retrying'::character varying])::text[]));

CREATE INDEX deliveries_status_next_attempt_at_index ON deliveries USING btree (status, next_attempt_at);

CREATE INDEX deliveries_waiting_index ON deliveries USING btree (destination_id, created_at) WHERE ((status)::text = ANY ((ARRAY['pending'::character varying, 'retrying'::character varying])::text[]));

CREATE INDEX deliveries_webhook_id_id_index ON deliveries USING btree (webhook_id, id);

CREATE INDEX delivery_attempts_created_at_index ON delivery_attempts USING btree (created_at);

CREATE INDEX delivery_attempts_delivery_id_index ON delivery_attempts USING btree (delivery_id);

CREATE INDEX oauth_grants_user_id_index ON oauth_grants USING btree (user_id);

CREATE INDEX oauth_tokens_expires_at_index ON oauth_tokens USING btree (expires_at);

CREATE INDEX oauth_tokens_grant_id_index ON oauth_tokens USING btree (grant_id);

CREATE INDEX sessions_last_activity_index ON sessions USING btree (last_activity);

CREATE INDEX sessions_user_id_index ON sessions USING btree (user_id);

CREATE UNIQUE INDEX sources_name_unique ON sources USING btree (lower((name)::text));

CREATE INDEX webhooks_duplicate_of_index ON webhooks USING btree (duplicate_of) WHERE (duplicate_of IS NOT NULL);

CREATE INDEX webhooks_source_id_created_at_index ON webhooks USING btree (source_id, created_at);

CREATE INDEX webhooks_source_id_dedupe_key_index ON webhooks USING btree (source_id, dedupe_key);

CREATE INDEX webhooks_source_id_id_index ON webhooks USING btree (source_id, id);

ALTER TABLE ONLY api_tokens
    ADD CONSTRAINT api_tokens_user_id_foreign FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY connections
    ADD CONSTRAINT connections_destination_id_foreign FOREIGN KEY (destination_id) REFERENCES destinations(id) ON DELETE CASCADE;

ALTER TABLE ONLY connections
    ADD CONSTRAINT connections_source_id_foreign FOREIGN KEY (source_id) REFERENCES sources(id) ON DELETE CASCADE;

ALTER TABLE ONLY deliveries
    ADD CONSTRAINT deliveries_destination_id_foreign FOREIGN KEY (destination_id) REFERENCES destinations(id) ON DELETE CASCADE;

ALTER TABLE ONLY deliveries
    ADD CONSTRAINT deliveries_webhook_id_foreign FOREIGN KEY (webhook_id) REFERENCES webhooks(id) ON DELETE CASCADE;

ALTER TABLE ONLY delivery_attempts
    ADD CONSTRAINT delivery_attempts_delivery_id_foreign FOREIGN KEY (delivery_id) REFERENCES deliveries(id) ON DELETE CASCADE;

ALTER TABLE ONLY oauth_codes
    ADD CONSTRAINT oauth_codes_grant_id_foreign FOREIGN KEY (grant_id) REFERENCES oauth_grants(id) ON DELETE CASCADE;

ALTER TABLE ONLY oauth_grants
    ADD CONSTRAINT oauth_grants_user_id_foreign FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY oauth_tokens
    ADD CONSTRAINT oauth_tokens_grant_id_foreign FOREIGN KEY (grant_id) REFERENCES oauth_grants(id) ON DELETE CASCADE;

ALTER TABLE ONLY webhooks
    ADD CONSTRAINT webhooks_source_id_foreign FOREIGN KEY (source_id) REFERENCES sources(id) ON DELETE CASCADE;


INSERT INTO users (id, name, email, password, role, created_at, updated_at) VALUES
    (1, 'Ada', 'ada@example.com', 'x', 'admin', '2026-11-01 09:00:00.123', '2026-11-01 09:00:00.123'),
    (2, 'Grace', 'grace@example.com', 'x', 'member', '2026-11-02 10:00:00', '2026-11-02 10:00:00'),
    (4, 'Linus', 'linus@example.com', 'x', 'viewer', '2026-11-02 10:00:00', '2026-11-02 10:00:00');

INSERT INTO sessions (id, user_id, payload, last_activity) VALUES ('old-session', 1, 'e30=', '2026-12-01 12:00:00');

INSERT INTO sources (id, name, token, created_at, updated_at) VALUES
    (1, 'Stripe', 'tok-stripe', '2026-11-03 08:00:00', '2026-11-03 08:00:00'),
    (3, 'GitHub', 'tok-github', '2026-11-04 08:00:00', '2026-11-04 08:00:00');

INSERT INTO destinations (id, url, created_at, updated_at) VALUES
    (1, 'https://app.example.com/hooks', '2026-11-03 08:00:01', '2026-11-03 08:00:01'),
    (2, 'https://billing.example.com/hooks', '2026-11-03 08:05:00', '2026-11-03 08:05:00');

INSERT INTO connections (id, source_id, destination_id, created_at, updated_at) VALUES
    (1, 1, 1, '2026-11-03 08:00:01', '2026-11-03 08:00:01'),
    (2, 1, 2, '2026-11-03 08:05:00', '2026-11-03 08:05:00'),
    (3, 3, 2, '2026-11-04 08:00:00', '2026-11-04 08:00:00');

INSERT INTO webhooks (id, source_id, method, headers, body, size, dedupe_key, duplicate_of, created_at, updated_at) VALUES
    (10, 1, 'POST', '[]', 'one', 3, 'k1', NULL, '2026-11-05 09:00:00', '2026-11-05 09:00:00'),
    (11, 1, 'POST', '[]', 'two', 3, 'k2', NULL, '2026-11-05 09:00:00', '2026-11-05 09:00:00'),
    (12, 1, 'POST', '[]', 'three', 5, 'k2', 11, '2026-11-05 09:00:00.001', '2026-11-05 09:00:00.001'),
    (14, 1, 'POST', '[]', 'four', 4, 'k4', NULL, '2026-11-06 09:00:00', '2026-11-06 09:00:00'),
    (15, 3, 'POST', '[]', 'five', 4, NULL, NULL, '2026-11-06 09:30:00', '2026-11-06 09:30:00');

INSERT INTO deliveries (id, webhook_id, destination_id, status, attempts_count, next_attempt_at, created_at, updated_at) VALUES
    (1, 10, 1, 'delivered', 1, '2026-11-05 09:00:00', '2026-11-05 09:00:00', '2026-11-05 09:00:01'),
    (2, 10, 2, 'failed', 2, '2026-11-05 09:00:00', '2026-11-05 09:00:00', '2026-11-05 09:10:00'),
    (3, 11, 1, 'pending', 0, '2026-11-05 09:00:00', '2026-11-05 09:00:00', '2026-11-05 09:00:00'),
    (4, 15, 2, 'retrying', 1, '2026-11-06 09:31:00', '2026-11-06 09:30:00', '2026-11-06 09:30:01');

INSERT INTO delivery_attempts (id, delivery_id, number, url, status_code, duration_ms, created_at, updated_at) VALUES
    (1, 1, 1, 'https://app.example.com/hooks', 200, 12, '2026-11-05 09:00:01', '2026-11-05 09:00:01'),
    (2, 2, 1, 'https://billing.example.com/hooks', 500, 30, '2026-11-05 09:00:01', '2026-11-05 09:00:01'),
    (3, 2, 2, 'https://billing.example.com/hooks', 500, 31, '2026-11-05 09:10:00', '2026-11-05 09:10:00');

INSERT INTO alerts (id, kind, target, created_at, updated_at) VALUES (1, 'email', 'ops@example.com', '2026-11-07 08:00:00', '2026-11-07 08:00:00');

INSERT INTO invites (id, email, token_hash, expires_at, role, created_at, updated_at) VALUES
    (1, 'new@example.com', 'invite-hash', '2026-12-31 00:00:00', 'member', '2026-11-08 08:00:00', '2026-11-08 08:00:00');

INSERT INTO api_tokens (id, user_id, name, token_hash, created_at, updated_at) VALUES
    (1, 1, 'Laptop', 'hash-1', '2026-11-09 08:00:00', '2026-11-09 08:00:00'),
    (2, 2, 'CI', 'hash-2', '2026-11-09 09:00:00', '2026-11-09 09:00:00');

INSERT INTO oauth_grants (id, user_id, client_id, client_name, redirect_host, scope, resource, created_at, updated_at) VALUES
    (1, 1, 'https://agent.example.com/client.json', 'Agent', 'agent.example.com', 'write', 'https://unmissed.example.com/mcp', '2026-11-10 08:00:00', '2026-11-10 08:00:00');

INSERT INTO oauth_codes (id, grant_id, code_hash, code_challenge, redirect_uri, expires_at) VALUES
    (1, 1, 'code-hash', 'challenge', 'https://agent.example.com/callback', '2026-11-10 08:10:00');

INSERT INTO oauth_tokens (id, grant_id, kind, token_hash, expires_at, created_at) VALUES
    (1, 1, 'access', 'access-hash', '2026-11-10 09:00:00', '2026-11-10 08:00:00'),
    (2, 1, 'refresh', 'refresh-hash', '2026-12-10 08:00:00', '2026-11-10 08:00:00');

INSERT INTO audit_entries (id, actor_id, actor_email, via, via_id, via_name, action, subject_id, subject_name, details, created_at) VALUES
    (1, 1, 'ada@example.com', 'session', NULL, NULL, 'team_created', NULL, NULL, '{}', '2026-11-01 09:00:01'),
    (2, 1, 'ada@example.com', 'session', NULL, NULL, 'source_created', 1, 'Stripe', '{"destination": "https://app.example.com/hooks", "destination_id": 1}', '2026-11-03 08:00:01'),
    (3, 1, 'ada@example.com', 'api_token', 1, 'Laptop', 'destination_connected', 2, 'https://billing.example.com/hooks', '{"source": "Stripe"}', '2026-11-03 08:05:00'),
    (4, 2, 'grace@example.com', 'session', NULL, NULL, 'webhook_resent', 14, '#14', '{"source": "Stripe", "destination": "https://billing.example.com/hooks", "destination_id": 2}', '2026-11-06 10:00:00'),
    (5, 2, 'grace@example.com', 'session', NULL, NULL, 'webhooks_resent', 1, 'Stripe', '{"count": 2, "rejected": 0, "filters": {"source_id": 1, "destination_id": 2, "status": "failed", "q": null, "since": null}, "destination": "https://billing.example.com/hooks"}', '2026-11-06 10:05:00'),
    (6, 2, 'grace@example.com', 'session', NULL, NULL, 'webhooks_resent', NULL, 'every source', '{"count": 1, "rejected": 0, "filters": {"status": "failed", "q": null, "since": null}}', '2026-11-06 10:06:00'),
    (7, 3, 'gone@example.com', 'session', NULL, NULL, 'token_created', 7, 'Old laptop', '{}', '2026-11-02 11:00:00'),
    (8, 1, 'ada@example.com', 'session', NULL, NULL, 'member_removed', 3, 'gone@example.com', '{}', '2026-11-07 09:00:00'),
    (9, 1, 'ada@example.com', 'oauth_client', 1, 'Agent', 'destination_deleted', 9, 'https://old.example.com/hooks', '{}', '2026-11-10 08:30:00'),
    (10, 1, 'ada@example.com', 'session', NULL, NULL, 'app_connected', 1, 'Agent', '{}', '2026-11-10 08:00:00'),
    (11, 2, 'grace@example.com', 'session', NULL, NULL, 'signed_in', NULL, NULL, '{}', '2026-11-11 08:00:00'),
    (12, 1, 'ada@example.com', 'session', NULL, NULL, 'alert_added', 1, 'ops@example.com', '{"kind": "email"}', '2026-11-07 08:00:00'),
    (13, 1, 'ada@example.com', 'session', NULL, NULL, 'invite_sent', 1, 'new@example.com', '{"role": "member"}', '2026-11-08 08:00:00');

INSERT INTO metric_counts (metric, subject_id, label, value) VALUES
    ('webhooks_received', 1, 'accepted', 4),
    ('webhooks_received', 1, 'duplicate', 1),
    ('webhooks_received', 8, 'accepted', 2),
    ('delivery_attempts', 1, 'success', 1),
    ('delivery_attempts', 2, 'failure', 2),
    ('deliveries_given_up', 2, '', 1);

SELECT setval('users_id_seq', 4);
