import { Form } from '@inertiajs/react';
import { Button, Field } from '@/components/ui';
import type { Source } from '@/types';

export default function SourceForm({ source, submitLabel }: { source?: Source; submitLabel: string }) {
    return (
        <Form
            action={source ? `/sources/${source.id}` : '/sources'}
            method={source ? 'put' : 'post'}
            className="space-y-5"
        >
            {({ errors, processing }) => (
                <>
                    <Field
                        label="Name"
                        name="name"
                        defaultValue={source?.name}
                        placeholder="Stripe"
                        required
                        autoFocus={!source}
                        hint="Who sends these webhooks. Only you see it."
                        error={errors.name}
                    />
                    <Field
                        label="Forward to"
                        name="forward_url"
                        type="url"
                        defaultValue={source?.forward_url}
                        placeholder="https://your-app.com/webhooks/stripe"
                        required
                        hint="Your app's webhook endpoint. Every webhook is sent here until your app accepts it."
                        error={errors.forward_url}
                    />
                    <Button type="submit" disabled={processing}>
                        {submitLabel}
                    </Button>
                </>
            )}
        </Form>
    );
}
