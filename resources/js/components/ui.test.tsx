import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vite-plus/test';
import { Button, Card, Field } from './ui';

function classesOf(markup: string) {
    return markup.match(/class="([^"]*)"/)![1].split(' ');
}

describe('className overrides', () => {
    it('lets a card take a different ring colour', () => {
        const classes = classesOf(renderToStaticMarkup(<Card className="ring-kingfisher">Body</Card>));

        expect(classes).toContain('ring-kingfisher');
        expect(classes).toContain('ring-1');
        expect(classes).not.toContain('ring-ink/10');
    });

    it('lets a button swap its theme colours and keep the rest', () => {
        const classes = classesOf(renderToStaticMarkup(<Button className="bg-ink text-paper px-6">Save</Button>));

        expect(classes).toEqual(
            expect.arrayContaining(['bg-ink', 'text-paper', 'px-6', 'hover:bg-amber-deep', 'text-sm']),
        );
        expect(classes).not.toContain('bg-amber');
        expect(classes).not.toContain('text-ink');
        expect(classes).not.toContain('px-4');
    });

    it('lets a field set its width and keep its control style and error state', () => {
        const markup = renderToStaticMarkup(<Field label="URL" error="Required" className="w-28" />);
        const classes = markup.match(/<input[^>]*class="([^"]*)"/)![1].split(' ');

        expect(classes).toEqual(expect.arrayContaining(['w-28', 'control']));
        expect(classes).not.toContain('w-full');
        expect(markup).toContain('aria-invalid="true"');
    });
});
