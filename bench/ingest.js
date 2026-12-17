// k6 load for the receiving endpoint. MODE=rate holds RATE requests a second for SECONDS whatever
// the latency, so a slow server shows as latency and dropped iterations rather than a lower rate.
// MODE=burst sends as fast as VUS connections can for SECONDS, for the most it takes in a burst.
import crypto from 'k6/crypto';
import exec from 'k6/execution';
import http from 'k6/http';

const url = __ENV.INGEST_URL;
const secret = __ENV.SECRET || '';
const seconds = Number(__ENV.SECONDS || 30);
const rate = Number(__ENV.RATE || 100);
const bodyBytes = Number(__ENV.BODY_BYTES || 1024);

// Order lines with random numbers, so the body compresses about as well as a real payload rather
// than shrinking to nothing in Postgres. The JSON around them takes the body to about BODY_BYTES.
const lines = [];
for (let length = 0; ;) {
    const sku = Math.floor(Math.random() * 1e6);
    const line = `{"sku":"SKU-${sku}","quantity":${1 + (sku % 9)},"price":${sku % 10000}}`;
    if (length + line.length + 1 > bodyBytes - 75) {
        break;
    }
    lines.push(line);
    length += line.length + 1;
}
const items = lines.join(',');

const maxVUs = Math.min(Math.max(rate, 50), 1000);

// Only a 2xx means Unmissed took the webhook; a redirect or anything else counts as failed.
http.setResponseCallback(http.expectedStatuses({ min: 200, max: 299 }));

export const options = {
    discardResponseBodies: true,
    maxRedirects: 0,
    summaryTrendStats: ['med', 'p(95)', 'p(99)', 'max'],
    scenarios: {
        ingest:
            __ENV.MODE === 'burst'
                ? { executor: 'constant-vus', vus: Number(__ENV.VUS || 64), duration: `${seconds}s` }
                : {
                      executor: 'constant-arrival-rate',
                      rate,
                      timeUnit: '1s',
                      duration: `${seconds}s`,
                      preAllocatedVUs: Math.min(rate, 200),
                      maxVUs,
                  },
    },
};

export default function () {
    const n = exec.scenario.iterationInTest;
    // Half are invoices, so a filter on `invoice.*` lets half through.
    const type = n % 2 === 0 ? 'invoice.paid' : 'customer.created';
    const body = `{"id":"evt_${exec.vu.idInTest}_${n}","type":"${type}","data":{"items":[${items}]}}`;
    const headers = { 'Content-Type': 'application/json' };
    if (secret) {
        headers['X-Bench-Signature'] = crypto.hmac('sha256', secret, body, 'hex');
    }

    http.post(url, body, { headers, timeout: '10s' });
}

export function handleSummary(data) {
    const metric = (name) => (data.metrics[name] ? data.metrics[name].values : {});
    const duration = metric('http_req_duration');
    const summary = {
        requests: metric('http_reqs').count || 0,
        rate: metric('http_reqs').rate || 0,
        failed: metric('http_req_failed').passes || 0,
        dropped: metric('dropped_iterations').count || 0,
        // The most VUs k6 saw busy at once; vus_max would only count the ones it had started.
        vus: metric('vus').max ?? null,
        maxVUs: __ENV.MODE === 'burst' ? Number(__ENV.VUS || 64) : maxVUs,
        p50: duration.med || 0,
        p95: duration['p(95)'] || 0,
        p99: duration['p(99)'] || 0,
        max: duration.max || 0,
    };

    return { stdout: `\nK6_SUMMARY ${JSON.stringify(summary)}\n` };
}
