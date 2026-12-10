const relative = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });

export function timeAgo(iso: string, now: number = Date.now()): string {
    const seconds = Math.round((new Date(iso).getTime() - now) / 1000);
    const abs = Math.abs(seconds);

    if (abs < 10) return seconds <= 0 ? 'just now' : 'in a few seconds';
    if (abs < 60) return relative.format(seconds, 'second');
    if (abs < 3600) return relative.format(Math.round(seconds / 60), 'minute');
    if (abs < 86400) return relative.format(Math.round(seconds / 3600), 'hour');

    return relative.format(Math.round(seconds / 86400), 'day');
}

export function dateTime(iso: string): string {
    return new Date(iso).toLocaleString(undefined, {
        dateStyle: 'medium',
        timeStyle: 'medium',
    });
}

/** The time of day alone, like "12:32 AM", for a list already grouped by day. */
export function clock(iso: string): string {
    return new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
}

function startOfDay(date: Date) {
    return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** "Today", "Yesterday", or the date, like "Monday, December 7", with the year only when it isn't this one. */
export function dayName(iso: string, now: Date = new Date()): string {
    const date = new Date(iso);
    const days = Math.round((startOfDay(now) - startOfDay(date)) / 86_400_000);

    if (days === 0) return 'Today';
    if (days === 1) return 'Yesterday';

    return date.toLocaleDateString(undefined, {
        weekday: 'long',
        month: 'long',
        day: 'numeric',
        year: date.getFullYear() === now.getFullYear() ? undefined : 'numeric',
    });
}

/** "Stripe, GitHub and Polar", the way the server writes lists in alerts. */
export function listOf(names: string[]): string {
    if (names.length < 2) return names.join('');

    return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

export function bytes(size: number): string {
    if (size < 1024) return `${size} B`;
    if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} KB`;

    return `${(size / 1024 / 1024).toFixed(1)} MB`;
}

/**
 * Indents JSON for reading by changing only the whitespace between tokens, so big numbers and repeated keys show
 * exactly as they were sent. Returns the body untouched when it isn't JSON.
 */
export function prettyBody(body: string, contentType: string | null): string {
    if (!contentType?.includes('json')) {
        return body;
    }

    try {
        JSON.parse(body);
    } catch {
        return body;
    }

    let out = '';
    let depth = 0;
    let inString = false;
    const newline = () => `\n${'  '.repeat(depth)}`;

    for (let i = 0; i < body.length; i++) {
        const char = body[i];

        if (inString) {
            out += char;
            if (char === '\\') out += body[++i];
            else if (char === '"') inString = false;
        } else if (char === '"') {
            inString = true;
            out += char;
        } else if (char === '{' || char === '[') {
            let next = i + 1;
            while (next < body.length && /\s/.test(body[next])) next++;
            if (body[next] === '}' || body[next] === ']') {
                out += char + body[next];
                i = next;
            } else {
                depth++;
                out += char + newline();
            }
        } else if (char === '}' || char === ']') {
            depth--;
            out += newline() + char;
        } else if (char === ',') {
            out += char + newline();
        } else if (char === ':') {
            out += ': ';
        } else if (!/\s/.test(char)) {
            out += char;
        }
    }

    return out;
}

/** A number with its noun, agreeing: "1 webhook", "2 webhooks". */
export function count(n: number, noun: string, plural = `${noun}s`): string {
    return `${n.toLocaleString()} ${n === 1 ? noun : plural}`;
}
