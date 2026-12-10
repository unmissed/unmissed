import type { Tone } from '@/components/ui';
import type { SourceHealth, SourceSummary } from '@/types';

/** What a source's health chip says, and the filter on its page that shows those webhooks. */
export function describeHealth(health: SourceHealth): { label: string; tone: Tone; query: string } {
    switch (health.state) {
        case 'down':
            return {
                label: health.count > 0 ? `App down · ${health.count.toLocaleString()} waiting` : 'App down',
                tone: 'red',
                query: '',
            };
        case 'gave_up':
            return { label: `${health.count.toLocaleString()} gave up`, tone: 'red', query: '?status=failed&since=7d' };
        case 'retrying':
            return { label: `${health.count.toLocaleString()} retrying`, tone: 'amber', query: '?status=retrying' };
        case 'rejected':
            return {
                label: `${health.count.toLocaleString()} rejected today`,
                tone: 'amber',
                query: '?status=rejected&since=24h',
            };
        case 'sending':
            return { label: `${health.count.toLocaleString()} sending`, tone: 'neutral', query: '?status=pending' };
        case 'healthy':
            return { label: 'All delivered', tone: 'good', query: '' };
    }
}

export function needsAttention(source: SourceSummary): boolean {
    const tone = source.health && describeHealth(source.health).tone;

    return tone === 'red' || tone === 'amber';
}

const severity: Record<Tone, number> = { red: 0, amber: 1, neutral: 2, good: 2 };

/** Sorts trouble first: red, then amber, then everything else. */
export function healthRank(source: SourceSummary): number {
    return source.health ? severity[describeHealth(source.health).tone] : 2;
}
