// Plays the orders app from the demo data (`bun run demo:load`), so it can go down and come back
// for real while you record. The demo leaves it stopped, which refuses connections, so Unmissed
// holds its webhooks. Run it with Bun, which reads `.env` for the database to retry from.
//
//   bun run demo:app          start it accepting webhooks, and retry what it missed right away
//   bun run demo:app --down   start it answering 503, like an app that's failing
//   bun run demo:app down     take the running one down
//   bun run demo:app up       bring the running one back
//   bun run demo:app send <receiving URL>
//                             send a new order to the Shopify source, signed as Shopify would
//                             with the demo's secret
//
// In its terminal, press d to take it down, u to bring it back and q to stop it.

import { createHmac } from 'node:crypto';
import { SQL } from 'bun';

const port = Number(process.env.DEMO_APP_PORT || 4600);
const base = `http://orders.localhost:${port}`;
const command = process.argv[2];

if (command === 'send') {
    process.exit(await send(process.argv[3]));
}
if (command === 'up' || command === 'down') {
    const response = await fetch(`${base}/_demo/${command}`, { method: 'POST' }).catch(() => null);
    if (!response?.ok) {
        console.error(`The orders app isn't running at ${base}. Start it with: bun run demo:app`);
        process.exit(1);
    }
    console.log(await response.text());
    process.exit(0);
}
if (command && command !== '--down') {
    console.error('Usage: bun run demo:app [--down | up | down | send <receiving URL>]');
    process.exit(1);
}

let up = command !== '--down';

async function handle(request) {
    const path = new URL(request.url).pathname;
    if (request.method === 'POST' && (path === '/_demo/up' || path === '/_demo/down')) {
        return new Response(await switchTo(path === '/_demo/up'));
    }
    if (request.method !== 'POST') {
        return new Response('Fernbrook orders (demo)\n');
    }

    const body = await request.text();
    console.log(`${clock()}  ${up ? 200 : 503}  ${eventOf(request.headers, body)}`);

    return up
        ? Response.json({ ok: true })
        : Response.json(
              { error: 'service_unavailable', message: 'Orders is restarting. Try again in a minute.' },
              { status: 503, headers: { 'retry-after': '60' } },
          );
}

async function switchTo(next) {
    up = next;
    if (!up) {
        return say('Down: answering 503, so Unmissed holds its webhooks.');
    }

    const retried = await retryHeld();
    return say(retried === null ? 'Up: accepting webhooks.' : `Up: accepting webhooks. Retrying ${retried} held now.`);
}

// Makes what Unmissed holds for this app due now, instead of after its backoff, which can be an
// hour. Returns how many, or null without a database to reach.
async function retryHeld() {
    // Without DB_SCHEMA, Unmissed uses the server's search path, so the tables go unqualified too.
    const schema = process.env.DB_SCHEMA || '';
    if (!process.env.DATABASE_URL || (schema && !/^[a-z_][a-z0-9_]*$/.test(schema))) {
        return null;
    }

    const prefix = schema ? `${schema}.` : '';
    const sql = new SQL(process.env.DATABASE_URL);
    try {
        const rows = await sql.unsafe(
            `UPDATE ${prefix}deliveries d SET next_attempt_at = now() AT TIME ZONE 'UTC'
             FROM ${prefix}destinations x
             WHERE x.id = d.destination_id AND x.url LIKE $1
               AND d.status = 'retrying' AND d.next_attempt_at > now() AT TIME ZONE 'UTC'
             RETURNING d.id`,
            [`${base}/%`],
        );
        return rows.length;
    } catch (error) {
        console.error(`Couldn't retry held webhooks: ${String(error)}`);
        return null;
    } finally {
        await sql.close();
    }
}

async function send(url) {
    if (!url?.startsWith('http')) {
        console.error("Usage: bun run demo:app send <receiving URL>, copied from the Shopify source's page.");
        return 1;
    }

    const number = 2000 + Math.floor(Math.random() * 8000);
    const now = new Date().toISOString().replace(/\.\d+Z$/, 'Z');
    const customer = { first_name: 'Hannah', last_name: 'Moreau', email: 'hannah.moreau@example.com' };
    const body = JSON.stringify({
        id: 6_200_000_000_000 + number,
        name: `#${number}`,
        order_number: number,
        email: customer.email,
        created_at: now,
        currency: 'USD',
        financial_status: 'paid',
        fulfillment_status: null,
        subtotal_price: '52.00',
        total_tax: '4.16',
        total_price: '65.11',
        customer,
        shipping_address: {
            name: 'Hannah Moreau',
            address1: '1824 SE Clinton St',
            city: 'Portland',
            province_code: 'OR',
            zip: '97214',
            country_code: 'US',
        },
        line_items: [
            { title: 'Stoneware Mug', variant_title: 'Moss', sku: 'FB-MUG-MOSS', quantity: 1, price: '28.00' },
            {
                title: 'Beeswax Taper Candles',
                variant_title: 'Set of 4',
                sku: 'FB-CANDLE-4',
                quantity: 1,
                price: '24.00',
            },
        ],
        shipping_lines: [{ title: 'Standard', price: '8.95' }],
    });
    // The Shopify source's secret in the demo data, from `database/seeders/demo/payloads.rs`.
    const signature = createHmac('sha256', 'demo-shopify-secret-not-real').update(body).digest('base64');

    const response = await fetch(url, {
        method: 'POST',
        headers: {
            'content-type': 'application/json',
            'user-agent': 'Shopify-Captain-Hook',
            'x-shopify-api-version': '2026-10',
            'x-shopify-hmac-sha256': signature,
            'x-shopify-shop-domain': 'fernbrook-goods.myshopify.com',
            'x-shopify-topic': 'orders/create',
            'x-shopify-triggered-at': now,
            'x-shopify-webhook-id': crypto.randomUUID(),
        },
        body,
        // A Porch dev URL has a certificate from Porch's own local authority.
        tls: { rejectUnauthorized: !new URL(url).hostname.endsWith('.localhost') },
    }).catch((error) => {
        console.error(`Couldn't reach ${url}: ${error}`);
        return null;
    });
    if (!response) {
        return 1;
    }
    console.log(`Sent order #${number}. Unmissed answered ${response.status}.`);

    return response.ok ? 0 : 1;
}

function eventOf(headers, body) {
    let json = null;
    try {
        json = JSON.parse(body);
    } catch {
        // Not JSON, so it's named by its headers alone.
    }
    const event = headers.get('x-shopify-topic') ?? json?.type ?? 'webhook';

    return [event, json?.name].filter(Boolean).join('  ');
}

function say(line) {
    console.log(`${clock()}  ${line}`);
    return line;
}

function clock() {
    return new Date().toLocaleTimeString('en-GB');
}

// `orders.localhost` resolves to both loopback addresses.
for (const hostname of ['127.0.0.1', '::1']) {
    Bun.serve({ hostname, port, fetch: handle });
}
console.log(`Orders app at ${base}/webhooks. Press d to take it down, u to bring it back, q to stop.`);
await switchTo(up);

if (process.stdin.isTTY) {
    process.stdin.setRawMode(true);
    process.stdin.on('data', (key) => {
        const pressed = key.toString();
        if (pressed === 'd') void switchTo(false);
        if (pressed === 'u') void switchTo(true);
        if (pressed === 'q' || pressed === '\u0003') process.exit(0);
    });
}
