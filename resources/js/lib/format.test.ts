import { describe, expect, it } from 'vite-plus/test';
import { listOf, prettyBody, count } from './format';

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
