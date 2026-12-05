import { Head, Link, usePage } from '@inertiajs/react';
import { cn } from 'cn';
import { buttonClass } from '@/components/ui';
import mark from '../../images/unmissed-mark-on-light.svg';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

export default function Error({ error }: Props) {
    const signedIn = usePage().props.auth?.user != null;

    return (
        <div className="flex min-h-screen animate-rise flex-col items-center justify-center px-6 text-center">
            <Head title={`${error.status} · Unmissed`} />
            <img src={mark} alt="" className="h-16 w-auto" />
            <p className="mt-6 font-mono text-sm text-ink-subtle">{error.status}</p>
            <h1 className="mt-1 text-xl font-bold text-ink">{error.message}</h1>
            <Link href={signedIn ? '/sources' : '/login'} className={cn(buttonClass('secondary'), 'mt-6')}>
                {signedIn ? 'Back to your sources' : 'Go to sign in'}
            </Link>
        </div>
    );
}
