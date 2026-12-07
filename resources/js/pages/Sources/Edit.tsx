import { router } from '@inertiajs/react';
import ConfirmDialog from '@/components/ConfirmDialog';
import SourceForm from '@/components/SourceForm';
import SourceHeader from '@/components/SourceHeader';
import { Card } from '@/components/ui';
import type { ConnectedDestination, Source } from '@/types';

export default function Edit({
    source,
    receiving_url,
    has_signing_secret,
    unreadable_secret,
    destinations,
}: {
    source: Source;
    receiving_url: string;
    has_signing_secret: boolean;
    unreadable_secret: boolean;
    destinations: ConnectedDestination[];
}) {
    return (
        <>
            <SourceHeader
                source={source}
                receivingUrl={receiving_url}
                destinations={destinations.map((destination) => destination.url)}
                tab="settings"
            />

            <div className="mt-8 max-w-2xl space-y-8">
                {unreadable_secret && (
                    <p
                        role="alert"
                        className="rounded-panel bg-amber/12 px-4 py-3 text-sm text-amber-ink ring-1 ring-amber/40"
                    >
                        This server's key can't read the signing secret, so webhooks to this source are being rejected.
                        Enter the secret from the sender again and save.
                    </p>
                )}

                <Card>
                    <SourceForm
                        source={source}
                        hasSigningSecret={has_signing_secret}
                        submitLabel="Save changes"
                        cancelHref={`/sources/${source.id}`}
                    />
                </Card>

                <section className="flex flex-wrap items-center justify-between gap-4 rounded-panel px-5 py-4 ring-1 ring-red-700/20 sm:px-6">
                    <div>
                        <h2 className="text-base font-semibold text-ink">Delete this source</h2>
                        <p className="mt-0.5 text-sm text-ink-muted">
                            The receiving URL stops working and its webhooks are deleted.
                        </p>
                    </div>
                    <ConfirmDialog
                        destructive
                        title={`Delete ${source.name}?`}
                        description="Its receiving URL stops working and its webhooks are deleted. Its destinations stay, with their history."
                        action="Delete source"
                        onConfirm={(visit) => router.delete(`/sources/${source.id}`, visit)}
                    >
                        Delete source
                    </ConfirmDialog>
                </section>
            </div>
        </>
    );
}

Edit.layout = ({ source }: { source: Source }) => ({ title: `${source.name} settings` });
