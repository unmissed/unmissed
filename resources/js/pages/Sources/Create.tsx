import { Link } from '@inertiajs/react';
import SourceForm from '@/components/SourceForm';
import { Card, PageHeader, eyebrowLinkClass } from '@/components/ui';

export default function Create() {
    return (
        <>
            <PageHeader
                eyebrow={
                    <Link href="/sources" className={eyebrowLinkClass}>
                        Sources
                    </Link>
                }
                title="New source"
                description="Name the service that sends you webhooks. You get a URL to give it next."
            />
            <Card className="mt-8 max-w-2xl">
                <SourceForm submitLabel="Create source" cancelHref="/sources" />
            </Card>
        </>
    );
}

Create.layout = { title: 'New source' };
