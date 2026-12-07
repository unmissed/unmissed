import { Link, router } from '@inertiajs/react';
import { cn } from 'cn';
import { useState } from 'react';
import { buttonClass, Card, linkClass, PageHeader } from '@/components/ui';
import { clock, dateTime, dayName } from '@/lib/format';

type Kind = 'sources' | 'destinations' | 'resends' | 'team' | 'tokens' | 'apps' | 'alerts' | 'sign_ins';

interface Entry {
    id: string;
    kind: Kind;
    sentence: string;
    lines: string[];
    created_at: string;
}

interface Filters {
    person: string | null;
    kind: Kind | null;
}

interface Props {
    entries: Entry[];
    people: { id: string; email: string }[];
    filters: Filters;
    older: string | null;
    paged: boolean;
    keep_days: number;
}

const kindLabels: Record<Kind, string> = {
    sources: 'Sources',
    destinations: 'Destinations',
    resends: 'Resends',
    team: 'Team',
    tokens: 'CLI tokens',
    apps: 'Connected apps',
    alerts: 'Alerts',
    sign_ins: 'Sign-ins',
};

/** Entries newest first, in runs of the same day, so a page reads as a timeline. */
function byDay(entries: Entry[]): [string, Entry[]][] {
    const days: [string, Entry[]][] = [];

    for (const entry of entries) {
        const day = dayName(entry.created_at);
        const last = days.at(-1);
        if (last?.[0] === day) last[1].push(entry);
        else days.push([day, [entry]]);
    }

    return days;
}

function query(filters: Filters, before?: string) {
    const params = new URLSearchParams();

    if (filters.person) params.set('person', filters.person);
    if (filters.kind) params.set('kind', filters.kind);
    if (before) params.set('before', before);

    const search = params.toString();

    return search ? `?${search}` : '';
}

export default function Index({ entries, people, filters, older, paged, keep_days }: Props) {
    // What's chosen, ahead of the page catching up, so a quick second change keeps the first.
    const [chosen, setChosen] = useState<Filters>(filters);
    const [busy, setBusy] = useState(false);
    const [failed, setFailed] = useState<Partial<Filters> | null>(null);
    const filtered = filters.person !== null || filters.kind !== null;

    function apply(next: Partial<Filters>) {
        const merged = { ...chosen, ...next };
        let settled = false;

        setChosen(merged);
        router.get(`/audit-log${query(merged)}`, undefined, {
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onStart: () => {
                setBusy(true);
                setFailed(null);
            },
            onCancel: () => (settled = true),
            onSuccess: () => (settled = true),
            onFinish: () => {
                setBusy(false);
                if (!settled) setFailed(next);
            },
        });
    }

    return (
        <>
            <PageHeader
                title="Audit log"
                description={`Who changed what, and who resent which webhooks, over the last ${keep_days} days. Only admins see this page.`}
            />

            <div className="mt-6 grid grid-cols-2 gap-2 sm:flex">
                <select
                    value={chosen.person ?? ''}
                    onChange={(event) => apply({ person: event.target.value || null })}
                    aria-label="Person"
                    className="control control-select min-w-0 sm:max-w-72"
                >
                    <option value="">Everyone</option>
                    {people.map((person) => (
                        <option key={person.id} value={person.id}>
                            {person.email}
                        </option>
                    ))}
                </select>
                <select
                    value={chosen.kind ?? ''}
                    onChange={(event) => apply({ kind: (event.target.value || null) as Kind | null })}
                    aria-label="Kind of change"
                    className="control control-select min-w-0"
                >
                    <option value="">Every kind</option>
                    {(Object.keys(kindLabels) as Kind[]).map((kind) => (
                        <option key={kind} value={kind}>
                            {kindLabels[kind]}
                        </option>
                    ))}
                </select>
                {failed && (
                    <p
                        role="alert"
                        className="col-span-2 flex flex-wrap items-center gap-x-3 text-sm text-red-700 sm:self-center"
                    >
                        Couldn’t update the log.
                        <button
                            type="button"
                            onClick={() => apply(failed)}
                            className={cn(linkClass, 'pointer-coarse:-my-3 pointer-coarse:py-3')}
                        >
                            Retry
                        </button>
                    </p>
                )}
            </div>

            <div
                aria-busy={busy || undefined}
                className="transition-opacity duration-200 ease-out aria-busy:opacity-50 aria-busy:delay-150"
            >
                {entries.length === 0 ? (
                    <Card className="mt-4 px-6 py-12 text-center">
                        <h3 className="font-semibold text-ink">
                            {paged ? 'No older entries' : filtered ? 'Nothing matches' : 'Nothing logged yet'}
                        </h3>
                        {!paged && (
                            <p className="mx-auto mt-2 max-w-md text-sm text-pretty text-ink-muted">
                                {filtered
                                    ? 'Try another person or kind of change.'
                                    : 'Changes to sources, destinations and the team show up here, with who made them.'}
                            </p>
                        )}
                        {filtered && !paged && (
                            <Link href="/audit-log" className={cn(buttonClass('secondary'), 'mt-4')}>
                                Clear filters
                            </Link>
                        )}
                    </Card>
                ) : (
                    <div className="mt-6 space-y-8">
                        {byDay(entries).map(([day, items]) => (
                            <section key={day} aria-label={day}>
                                <h2 className="sticky top-14 z-10 -mx-1 bg-paper/95 px-1 py-1.5 text-sm font-semibold text-ink backdrop-blur-sm lg:top-0">
                                    {day}
                                </h2>
                                <Card className="mt-2">
                                    <ol className="divide-y divide-ink/8">
                                        {items.map((entry) => (
                                            <li
                                                key={entry.id}
                                                className="grid gap-x-4 gap-y-1 px-4 py-3 sm:grid-cols-[4.5rem_minmax(0,1fr)] sm:px-5"
                                            >
                                                <time
                                                    dateTime={entry.created_at}
                                                    title={dateTime(entry.created_at)}
                                                    className="text-[13px] whitespace-nowrap text-ink-subtle tabular-nums sm:pt-px"
                                                >
                                                    {clock(entry.created_at)}
                                                </time>
                                                <div className="min-w-0">
                                                    <p className="text-sm wrap-anywhere text-ink">
                                                        <span className="mr-2 inline-block rounded-full bg-ink/7 px-2 py-px align-[1px] text-[11px] font-semibold text-ink-muted">
                                                            {kindLabels[entry.kind]}
                                                        </span>
                                                        {entry.sentence}
                                                    </p>
                                                    {entry.lines.length > 0 && (
                                                        <ul className="mt-1.5 space-y-0.5 border-l border-ink/12 pl-3 text-[13px] leading-5 wrap-anywhere text-ink-muted">
                                                            {entry.lines.map((line) => (
                                                                <li key={line}>{line}</li>
                                                            ))}
                                                        </ul>
                                                    )}
                                                </div>
                                            </li>
                                        ))}
                                    </ol>
                                </Card>
                            </section>
                        ))}
                    </div>
                )}
            </div>

            {(older !== null || paged) && (
                <div className="mt-4 flex gap-2">
                    {paged && (
                        <Link href={`/audit-log${query(filters)}`} className={buttonClass('secondary')}>
                            Newest
                        </Link>
                    )}
                    {older !== null && (
                        <Link href={`/audit-log${query(filters, older)}`} className={buttonClass('secondary')}>
                            Older
                        </Link>
                    )}
                </div>
            )}
        </>
    );
}

Index.layout = { title: 'Audit log' };
