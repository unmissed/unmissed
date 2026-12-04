import { Link } from '@inertiajs/react';
import SourceForm from '@/components/SourceForm';
import { Card, PageHeader } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';

export default function Create() {
    return (
        <AppLayout title="New source">
            <PageHeader
                eyebrow={
                    <Link href="/sources" className="hover:text-ink">
                        Sources
                    </Link>
                }
                title="New source"
            />
            <Card className="mt-6 max-w-2xl p-6">
                <SourceForm submitLabel="Create source" />
            </Card>
        </AppLayout>
    );
}
