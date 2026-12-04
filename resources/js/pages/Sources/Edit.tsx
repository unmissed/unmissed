import { Form, Link, router } from '@inertiajs/react';
import SourceForm from '@/components/SourceForm';
import { Button, Card, CopyField, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import type { Destination, Source } from '@/types';

export default function Edit({
    source,
    receiving_url,
    has_signing_secret,
    destinations,
}: {
    source: Source;
    receiving_url: string;
    has_signing_secret: boolean;
    destinations: Destination[];
}) {
    function destroy() {
        if (confirm(`Delete ${source.name}? Its receiving URL stops working and its webhooks are deleted.`)) {
            router.delete(`/sources/${source.id}`);
        }
    }

    return (
        <AppLayout title={`Edit ${source.name}`}>
            <PageHeader
                eyebrow={
                    <Link href={`/sources/${source.id}`} className="hover:text-ink">
                        {source.name}
                    </Link>
                }
                title="Edit source"
            />

            <div className="mt-6 max-w-2xl space-y-6">
                <Card className="p-6">
                    <div className="mb-5">
                        <div className="text-sm font-semibold text-ink">Receiving URL</div>
                        <div className="mt-1.5">
                            <CopyField value={receiving_url} label="Copy receiving URL" />
                        </div>
                    </div>
                    <SourceForm source={source} hasSigningSecret={has_signing_secret} submitLabel="Save" />
                </Card>

                <Card className="p-6">
                    <div className="text-sm font-semibold text-ink">Destinations</div>
                    <p className="mt-1 text-sm text-ink/65">
                        Every webhook is sent to each of these, and each one is retried on its own.
                    </p>
                    <div className="mt-4 space-y-3">
                        {destinations.map((destination) => (
                            <DestinationRow
                                key={destination.id}
                                destination={destination}
                                removable={destinations.length > 1}
                            />
                        ))}
                    </div>
                    <Form
                        action={`/sources/${source.id}/destinations`}
                        method="post"
                        errorBag="new-destination"
                        resetOnSuccess
                        className="mt-5 border-t border-ink/10 pt-5"
                    >
                        {({ errors, processing }) => (
                            <>
                                <input type="hidden" name="_form" value="new-destination" />
                                <label className="text-sm font-semibold text-ink" htmlFor="new-destination-url">
                                    Add a destination
                                </label>
                                <div className="mt-1.5 flex gap-2">
                                    <UrlInput
                                        id="new-destination-url"
                                        placeholder="https://analytics.example.com/hooks"
                                    />
                                    <Button type="submit" disabled={processing}>
                                        Add
                                    </Button>
                                </div>
                                {errors.url && <FieldError message={errors.url} />}
                            </>
                        )}
                    </Form>
                </Card>

                <Card className="flex flex-wrap items-center justify-between gap-4 p-6">
                    <div>
                        <div className="text-sm font-semibold text-ink">Delete this source</div>
                        <p className="mt-1 text-sm text-ink/65">
                            The receiving URL stops working and its webhooks are deleted.
                        </p>
                    </div>
                    <Button variant="danger" onClick={destroy}>
                        Delete source
                    </Button>
                </Card>
            </div>
        </AppLayout>
    );
}

function DestinationRow({ destination, removable }: { destination: Destination; removable: boolean }) {
    const bag = `destination-${destination.id}`;

    function remove() {
        if (confirm(`Stop sending webhooks to ${destination.url}? Its delivery history is deleted too.`)) {
            router.delete(`/destinations/${destination.id}`, { preserveScroll: true });
        }
    }

    return (
        <Form
            action={`/destinations/${destination.id}`}
            method="put"
            errorBag={bag}
            options={{ preserveScroll: true }}
            setDefaultsOnSuccess
        >
            {({ errors, processing, isDirty }) => (
                <>
                    <input type="hidden" name="_form" value={bag} />
                    <div className="flex gap-2">
                        <UrlInput defaultValue={destination.url} aria-label="Destination URL" />
                        {isDirty && (
                            <Button type="submit" variant="secondary" disabled={processing}>
                                Save
                            </Button>
                        )}
                        {removable && (
                            <Button type="button" variant="danger" onClick={remove}>
                                Remove
                            </Button>
                        )}
                    </div>
                    {errors.url && <FieldError message={errors.url} />}
                </>
            )}
        </Form>
    );
}

function UrlInput(props: { id?: string; defaultValue?: string; placeholder?: string; 'aria-label'?: string }) {
    return (
        <input
            name="url"
            type="url"
            required
            className="block min-w-0 flex-1 rounded-lg border border-ink/20 bg-white px-3 py-2 font-mono text-[13px] text-ink shadow-xs outline-none placeholder:text-ink/35 focus:border-kingfisher focus:ring-2 focus:ring-kingfisher/25"
            {...props}
        />
    );
}

function FieldError({ message }: { message: string }) {
    return <span className="mt-1.5 block text-xs font-medium text-red-700">{message}</span>;
}
