import { Link } from '@inertiajs/react';
import SourceForm from '@/components/SourceForm';
import { Card, PageHeader, Section, eyebrowLinkClass } from '@/components/ui';
import AppLayout from '@/layouts/AppLayout';

export default function Create() {
    return (
        <AppLayout title="New source">
            <PageHeader
                eyebrow={
                    <Link href="/sources" className={eyebrowLinkClass}>
                        Sources
                    </Link>
                }
                title="New source"
            />
            <Section
                className="mt-8"
                title="Settings"
                description="Who sends these webhooks and where they go. You get a receiving URL to give the sender as soon as you create it."
            >
                <Card className="p-6">
                    <SourceForm submitLabel="Create source" />
                </Card>
            </Section>
        </AppLayout>
    );
}
