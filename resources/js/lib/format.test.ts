import { describe, expect, it } from 'vite-plus/test';
import { count, dayName, listOf, prettyBody } from './format';

describe('prettyBody', () => {
    it('indents JSON without changing its values', () => {
        const body = '{"id":12345678901234567890,"id":"again","note":"a, b: {c}","tags":[],"nested":{"ok":true}}';

        expect(prettyBody(body, 'application/json')).toBe(
            [
                '{',
                '  "id": 12345678901234567890,',
                '  "id": "again",',
                '  "note": "a, b: {c}",',
                '  "tags": [],',
                '  "nested": {',
                '    "ok": true',
                '  }',
                '}',
            ].join('\n'),
        );
    });

    it('keeps empty objects and arrays on one line, whatever the spacing inside them', () => {
        expect(prettyBody('{"a": [ ], "b": {\n\t},"c":[1]}', 'application/json')).toBe(
            ['{', '  "a": [],', '  "b": {},', '  "c": [', '    1', '  ]', '}'].join('\n'),
        );
    });

    it('formats a big body of empty arrays in linear time', () => {
        const body = `[${'[ ],'.repeat(200_000)}[]]`;
        const started = performance.now();

        const pretty = prettyBody(body, 'application/json');

        expect(performance.now() - started).toBeLessThan(2_000);
        expect(pretty.split('\n')).toHaveLength(200_003);
        expect(pretty.startsWith('[\n  [],\n  [],')).toBe(true);
    });

    it('leaves a body alone when it is not JSON', () => {
        expect(prettyBody('{not json', 'application/json')).toBe('{not json');
        expect(prettyBody('{"a":1}', 'text/plain')).toBe('{"a":1}');
    });
});

describe('listOf', () => {
    it('joins names the way alerts do', () => {
        expect(listOf([])).toBe('');
        expect(listOf(['Stripe'])).toBe('Stripe');
        expect(listOf(['GitHub', 'Stripe'])).toBe('GitHub and Stripe');
        expect(listOf(['GitHub', 'Polar', 'Stripe'])).toBe('GitHub, Polar and Stripe');
    });
});

describe('count', () => {
    it('makes the noun agree with the number', () => {
        expect(count(1, 'webhook')).toBe('1 webhook');
        expect(count(0, 'webhook')).toBe('0 webhooks');
        expect(count(1200, 'destination')).toBe('1,200 destinations');
    });
});

describe('dayName', () => {
    const now = new Date(2026, 11, 8, 9, 30);

    it('names the last two days and dates the rest', () => {
        expect(dayName(new Date(2026, 11, 8, 0, 5).toISOString(), now)).toBe('Today');
        expect(dayName(new Date(2026, 11, 7, 23, 59).toISOString(), now)).toBe('Yesterday');
        expect(dayName(new Date(2026, 11, 5, 12).toISOString(), now)).not.toMatch(/2026/);
        expect(dayName(new Date(2025, 11, 5, 12).toISOString(), now)).toMatch(/2025/);
    });
});
