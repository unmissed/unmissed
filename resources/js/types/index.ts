export type Role = 'admin' | 'member' | 'viewer';

export type DeliveryStatus = 'pending' | 'retrying' | 'delivered' | 'failed';

/** Why Unmissed stopped a delivery before giving up on it. */
export type StopReason = 'disconnected' | 'replaced' | 'unchecked';

export type SignatureScheme =
    | 'stripe'
    | 'github'
    | 'shopify'
    | 'slack'
    | 'polar'
    | 'supabase'
    | 'clerk'
    | 'resend'
    | 'dodo_payments'
    | 'lemon_squeezy'
    | 'cal_com'
    | 'mercury'
    | 'standard_webhooks'
    | 'hmac';

export interface Source {
    id: string;
    name: string;
    signature_scheme: SignatureScheme | null;
    signature_header: string | null;
    dedupe_by: 'content' | 'id' | null;
    dedupe_on: FilterOn | null;
    dedupe_field: string | null;
    retention_days: number | null;
    created_at: string;
    updated_at: string;
}

export type FilterOn = 'body' | 'header';

export interface Destination {
    id: string;
    url: string;
    rate_limit: number | null;
    rate_limit_per: RatePer | null;
    last_delivered_at: string | null;
    /** Whether Unmissed signs what it sends here, in place of the sender's signature. */
    signing: boolean;
    /** While signing, whether webhooks whose signature wasn't checked still come here. */
    allow_unchecked: boolean;
}

/** A destination as one source sees it: its settings, this source's filter, and the other sources sending there. */
export interface ConnectedDestination extends Destination {
    filter_on: FilterOn | null;
    filter_field: string | null;
    filter_values: string | null;
    rate: string | null;
    shared_with: string[];
}

/** A destination another source uses, offered for connecting. */
export interface DestinationChoice {
    id: string;
    url: string;
    sources: string[];
}

/** A destination with what's happening to it, from every source sending there. */
export interface DestinationHealth extends Destination {
    rate: string | null;
    down_since: string | null;
    waiting: number;
    sources: { id: string; name: string; waiting: number }[];
}

export interface DestinationDelivery {
    id: string;
    webhook_id: string;
    source_id: string;
    source_name: string;
    event_type: string | null;
    method: string;
    status: DeliveryStatus;
    attempts_count: number;
    next_attempt_at: string;
    last_status_code: number | null;
    created_at: string;
}

export type RatePer = 'second' | 'minute';

export type SourceHealth =
    | { state: 'down' | 'gave_up' | 'retrying' | 'rejected' | 'sending'; count: number }
    | { state: 'healthy' };

export interface SourceSummary extends Source {
    /** Hidden from viewers, since anyone with it can send webhooks. */
    receiving_url: string | null;
    destinations: string[];
    webhooks_count: number;
    last_received_at: string | null;
    health: SourceHealth | null;
    signatures_unchecked: boolean;
}

export interface EventRow {
    id: string;
    method: string;
    event_type: string | null;
    size: number;
    content_type: string | null;
    created_at: string;
    rejection: string | null;
    duplicate_of: string | null;
    status: DeliveryStatus | null;
    destinations_count: number;
    delivered_count: number;
    most_attempts: number | null;
    next_attempt_at: string | null;
    last_status_code: number | null;
}

export type EventStatus = 'failed' | 'retrying' | 'pending' | 'delivered' | 'rejected' | 'duplicate' | 'skipped';

export interface EventFilters {
    status: EventStatus | null;
    q: string | null;
    since: '1h' | '24h' | '7d' | '30d' | null;
}

export interface Webhook {
    id: string;
    source_id: string;
    method: string;
    event_type: string | null;
    content_type: string | null;
    size: number;
    rejection: string | null;
    duplicate_of: string | null;
    created_at: string;
}

export interface DeliveryAttempt {
    id: string;
    number: number;
    url: string;
    status_code: number | null;
    error: string | null;
    response_body: string | null;
    duration_ms: number;
    created_at: string;
}

export interface Delivery {
    id: string;
    destination_id: string;
    url: string | null;
    status: DeliveryStatus;
    attempts_count: number;
    next_attempt_at: string;
    delivered_at: string | null;
    last_status_code: number | null;
    last_error: string | null;
    stop_reason: StopReason | null;
    created_at: string;
    attempts: DeliveryAttempt[];
}

declare module '@inertiajs/core' {
    export interface InertiaConfig {
        sharedPageProps: {
            name: string;
            auth: { user: { email: string; role: Role } | null };
            status: string | null;
            in_docker: boolean;
        };
        flashDataType: {
            toast?: string;
            invite_link?: string;
            invite_email?: string;
            reset_link?: string;
            reset_email?: string;
            token?: string;
        };
    }
}

export type AlertKind = 'email' | 'slack' | 'discord' | 'webhook';

export interface Alert {
    id: string;
    name: string;
    kind: AlertKind;
    /** The full address, for admins editing it. Lists show `to` instead. */
    target: string;
    /** Where it goes, safe to show: the email address, or only the host of a URL. */
    to: string;
    enabled: boolean;
}

export interface Outage {
    host: string;
    since: string;
    destination_id: string;
    sources: string[];
    waiting: number;
}
