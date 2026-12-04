import { Link, router } from '@inertiajs/react';
import SourceForm from '@/components/SourceForm';
import { Button, Card, CopyField, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';
import type { Source } from '@/types';

export default function Edit({
    source,
    receiving_url,
    has_signing_secret,
}: {
    source: Source;
    receiving_url: string;
    has_signing_secret: boolean;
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
