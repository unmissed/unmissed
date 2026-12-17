// Sets up a fresh benchmark stack the way a person would: creates the admin with the setup code from
// the server log, makes an API token, then adds a source and its destinations through the API.
// Prints one line, `SEED {json}`, with what the load generator needs.

const app = process.env.APP_URL ?? 'http://app:8080';
const setupCode = required('SETUP_CODE');
const destinations = Number(process.env.DESTINATIONS ?? 1);
const sinkUrl = process.env.SINK_URL ?? 'http://sink:8080';
const signed = process.env.SIGNED === '1';
const filter = process.env.FILTER ?? '';

const cookies = new Map<string, string>();

// The browser's same-origin header passes the CSRF check, as it does for the dashboard itself.
async function browser(method: string, path: string, body?: unknown): Promise<Response> {
    const response = await fetch(app + path, {
        method,
        redirect: 'manual',
        headers: {
            'Sec-Fetch-Site': 'same-origin',
            'X-Inertia': 'true',
            'Content-Type': 'application/json',
            Accept: 'text/html, application/xhtml+xml',
            Cookie: [...cookies].map(([name, value]) => `${name}=${value}`).join('; '),
        },
        body: body === undefined ? undefined : JSON.stringify(body),
    });
    for (const cookie of response.headers.getSetCookie()) {
        const [pair] = cookie.split(';');
        const at = pair.indexOf('=');
        cookies.set(pair.slice(0, at), pair.slice(at + 1));
    }

    return response;
}

async function api(token: string, path: string, body: unknown): Promise<any> {
    const response = await fetch(`${app}/api/v1${path}`, {
        method: 'POST',
        headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify(body),
    });
    const json = await response.json();
    if (!response.ok) {
        fail(`POST /api/v1${path} answered ${response.status}: ${JSON.stringify(json)}`);
    }

    return json;
}

await browser('GET', '/setup');
const password = crypto.randomUUID();
const setup = await browser('POST', '/setup', {
    setup_code: setupCode,
    email: 'bench@example.com',
    password,
    password_confirmation: password,
});
if (setup.status >= 400 || (setup.headers.get('location') ?? '').includes('/setup')) {
    fail(`Setup answered ${setup.status} ${setup.headers.get('location') ?? ''}: ${await setup.text()}`);
}

const tokens = await browser('POST', '/tokens', { name: 'bench' });
const token: string | undefined = (await tokens.json().catch(() => ({})))?.flash?.token;
if (!token) {
    fail(`Making an API token answered ${tokens.status} without one.`);
}

const secret = signed ? crypto.randomUUID().replaceAll('-', '') : '';
const source = await api(token, '/sources', {
    name: 'Bench',
    ...(signed ? { signature_scheme: 'hmac', signature_header: 'x-bench-signature', signing_secret: secret } : {}),
});

for (let n = 1; n <= destinations; n++) {
    const destination = await api(token, '/destinations', { url: `${sinkUrl}/d${n}` });
    await api(token, `/sources/${source.id}/destinations`, {
        destination_id: destination.id,
        ...(filter ? { filter_on: 'body', filter_field: 'type', filter_values: filter } : {}),
    });
}

console.log(`SEED ${JSON.stringify({ ingestUrl: source.receiving_url, secret })}`);

function required(name: string): string {
    const value = process.env[name];
    if (!value) {
        fail(`${name} isn't set.`);
    }

    return value;
}

function fail(message: string): never {
    console.error(message);
    process.exit(1);
}
