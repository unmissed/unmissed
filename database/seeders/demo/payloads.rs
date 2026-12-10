//! Webhooks shaped like each sender's real ones: their event types, IDs, nested bodies and header
//! names. Every ID, email and address is made up, and every signature is made with a demo secret.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use laravel::time::Timestamp;
use serde_json::{Value, json};
use sha2::Sha256;

pub const STRIPE_SECRET: &str = "whsec_demo_only_not_a_real_secret";
pub const GITHUB_SECRET: &str = "demo-github-secret-not-real";
pub const SHOPIFY_SECRET: &str = "demo-shopify-secret-not-real";
/// Clerk and Resend sign through Svix, whose secrets are base64 after `whsec_`. This one decodes
/// to "demo signing key, not a real one".
pub const SVIX_SECRET: &str = "whsec_ZGVtbyBzaWduaW5nIGtleSwgbm90IGEgcmVhbCBvbmU=";

const REPOSITORY: &str = "fernbrook/storefront";
const SHOP: &str = "fernbrook-goods.myshopify.com";

pub struct Payload {
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Repeatable randomness, so loading the demo twice gives the same webhooks.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    pub fn between(&mut self, low: i64, high: i64) -> i64 {
        low + self.below((high - low + 1) as u64) as i64
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    /// A number in [0, 1).
    pub fn fraction(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }

    fn text(&mut self, alphabet: &[u8], length: usize) -> String {
        (0..length)
            .map(|_| alphabet[self.below(alphabet.len() as u64) as usize] as char)
            .collect()
    }

    pub fn alnum(&mut self, length: usize) -> String {
        self.text(
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            length,
        )
    }

    pub fn hex(&mut self, length: usize) -> String {
        self.text(b"0123456789abcdef", length)
    }

    pub fn digits(&mut self, length: usize) -> u64 {
        let low = 10u64.pow(length as u32 - 1);
        low + self.below(9 * low)
    }

    pub fn uuid(&mut self) -> String {
        let hex = self.hex(32);
        format!(
            "{}-{}-4{}-a{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[13..16],
            &hex[17..20],
            &hex[20..32]
        )
    }
}

struct Customer {
    first: &'static str,
    last: &'static str,
    city: &'static str,
    state: &'static str,
    zip: &'static str,
}

impl Customer {
    fn name(&self) -> String {
        format!("{} {}", self.first, self.last)
    }

    fn email(&self) -> String {
        format!("{}.{}@example.com", self.first, self.last).to_lowercase()
    }
}

const CUSTOMERS: [Customer; 10] = [
    Customer {
        first: "Hannah",
        last: "Moreau",
        city: "Portland",
        state: "OR",
        zip: "97214",
    },
    Customer {
        first: "Daniel",
        last: "Osei",
        city: "Austin",
        state: "TX",
        zip: "78704",
    },
    Customer {
        first: "Mei",
        last: "Tanaka",
        city: "Seattle",
        state: "WA",
        zip: "98103",
    },
    Customer {
        first: "Carlos",
        last: "Mendes",
        city: "Denver",
        state: "CO",
        zip: "80205",
    },
    Customer {
        first: "Aisha",
        last: "Bello",
        city: "Chicago",
        state: "IL",
        zip: "60614",
    },
    Customer {
        first: "Lukas",
        last: "Brandt",
        city: "Minneapolis",
        state: "MN",
        zip: "55408",
    },
    Customer {
        first: "Grace",
        last: "Whitfield",
        city: "Asheville",
        state: "NC",
        zip: "28801",
    },
    Customer {
        first: "Ravi",
        last: "Iyer",
        city: "San Jose",
        state: "CA",
        zip: "95126",
    },
    Customer {
        first: "Sofia",
        last: "Lindqvist",
        city: "Brooklyn",
        state: "NY",
        zip: "11215",
    },
    Customer {
        first: "Owen",
        last: "Gallagher",
        city: "Boston",
        state: "MA",
        zip: "02130",
    },
];

const STREETS: [&str; 6] = [
    "1824 SE Clinton St",
    "402 Elm Ave",
    "77 Linden Ct",
    "2290 Maple Ridge Rd",
    "15 Harbor View Dr",
    "938 W Fulton St",
];

/// (title, variant, SKU, price in cents)
const PRODUCTS: [(&str, &str, &str, i64); 6] = [
    ("Stoneware Mug", "Moss", "FB-MUG-MOSS", 2800),
    ("Linen Tea Towel", "Oat", "FB-TOWEL-OAT", 1800),
    ("Beeswax Taper Candles", "Set of 4", "FB-CANDLE-4", 2400),
    ("Walnut Serving Board", "Large", "FB-BOARD-L", 6400),
    ("Ceramic Planter", "Small / Chalk", "FB-PLANT-S", 3600),
    ("Hand-thrown Bowl", "Speckled", "FB-BOWL-SPK", 4200),
];

/// (plan nickname, price ID, cents a month)
const PLANS: [(&str, &str, i64); 2] = [
    ("Fernbrook Club Monthly", "price_1QhVb2Fq8mXbZ0kD3n7Tz4Lc", 3900),
    ("Fernbrook Club Annual", "price_1QhVcSFq8mXbZ0kDw1Xy8RmP", 39000),
];

const GITHUB_USERS: [(&str, u64); 4] = [
    ("priya-raman", 58_213_904),
    ("sokafor", 71_402_118),
    ("lenafischer", 44_910_276),
    ("maya-chen-dev", 39_087_512),
];

const BRANCHES: [&str; 5] = [
    "main",
    "fix/cart-rounding",
    "feat/gift-notes",
    "chore/bump-deps",
    "feat/club-pause",
];

const COMMIT_MESSAGES: [&str; 8] = [
    "Round cart totals before applying discounts",
    "Add a gift note field to checkout",
    "Retry Shopify inventory sync on 429",
    "Bump stripe-node to 18.2.0",
    "Let club members pause for a month",
    "Fix order confirmation email for multi-item orders",
    "Cache product images for 1 day",
    "Show estimated delivery date on the cart page",
];

pub fn stripe(dice: &mut Dice, event: &str, at: i64) -> Payload {
    let customer = dice.pick(&CUSTOMERS);
    let (plan, price, amount) = *dice.pick(&PLANS);
    let customer_id = format!("cus_{}", dice.alnum(14));
    let subscription_id = format!("sub_1Q{}", dice.alnum(22));
    let invoice_id = format!("in_1Q{}", dice.alnum(22));
    let intent_id = format!("pi_3Q{}", dice.alnum(22));
    let charge_id = format!("ch_3Q{}", dice.alnum(22));
    let period_end = at + if amount > 10_000 { 365 * 86_400 } else { 30 * 86_400 };
    let address = json!({
        "city": customer.city, "country": "US", "line1": dice.pick(&STREETS), "line2": null,
        "postal_code": customer.zip, "state": customer.state
    });

    let invoice = |dice: &mut Dice, status: &str, paid: bool| {
        json!({
            "id": invoice_id, "object": "invoice", "account_country": "US", "account_name": "Fernbrook Goods",
            "amount_due": amount, "amount_paid": if paid { amount } else { 0 }, "amount_remaining": if paid { 0 } else { amount },
            "attempt_count": if paid { 1 } else { dice.between(1, 3) }, "attempted": true, "auto_advance": !paid,
            "billing_reason": "subscription_cycle", "collection_method": "charge_automatically", "created": at - 3600,
            "currency": "usd", "customer": customer_id, "customer_email": customer.email(), "customer_name": customer.name(),
            "hosted_invoice_url": format!("https://invoice.stripe.com/i/acct_1QhVa9Fq8mXbZ0kD/test_{}", dice.alnum(40)),
            "lines": {
                "object": "list", "has_more": false, "total_count": 1, "url": format!("/v1/invoices/{invoice_id}/lines"),
                "data": [{
                    "id": format!("il_1Q{}", dice.alnum(22)), "object": "line_item", "amount": amount, "currency": "usd",
                    "description": format!("1 × {plan}"), "period": { "start": at, "end": period_end },
                    "pricing": { "price_details": { "price": price, "product": "prod_RbQx4mT2wJkLn8" }, "type": "price_details" },
                    "quantity": 1, "subscription": subscription_id
                }]
            },
            "livemode": false, "next_payment_attempt": if paid { Value::Null } else { json!(at + 3 * 86_400) },
            "number": format!("FB-{}", dice.digits(4)), "paid": paid, "period_end": at, "period_start": at - 30 * 86_400,
            "status": status, "subscription": subscription_id, "subtotal": amount, "total": amount
        })
    };

    let object = match event {
        "checkout.session.completed" => json!({
            "id": format!("cs_test_a1{}", dice.alnum(56)), "object": "checkout.session", "amount_subtotal": amount,
            "amount_total": amount, "cancel_url": "https://fernbrook.example/club", "created": at - 95, "currency": "usd",
            "customer": customer_id, "customer_creation": "always",
            "customer_details": { "address": address, "email": customer.email(), "name": customer.name(), "phone": null, "tax_exempt": "none" },
            "expires_at": at + 86_305, "invoice": invoice_id, "livemode": false,
            "metadata": { "plan": plan, "source": "club_landing_page" }, "mode": "subscription", "payment_status": "paid",
            "status": "complete", "subscription": subscription_id,
            "success_url": "https://fernbrook.example/club/welcome?session_id={CHECKOUT_SESSION_ID}",
            "total_details": { "amount_discount": 0, "amount_shipping": 0, "amount_tax": 0 }
        }),
        "payment_intent.succeeded" => json!({
            "id": intent_id, "object": "payment_intent", "amount": amount, "amount_capturable": 0, "amount_received": amount,
            "capture_method": "automatic_async", "client_secret": format!("{intent_id}_secret_redacted"),
            "confirmation_method": "automatic", "created": at - 4, "currency": "usd", "customer": customer_id,
            "description": "Subscription update", "latest_charge": charge_id, "livemode": false, "metadata": {},
            "payment_method": format!("pm_1Q{}", dice.alnum(22)),
            "payment_method_options": { "card": { "request_three_d_secure": "automatic" } },
            "payment_method_types": ["card", "link"], "receipt_email": customer.email(), "status": "succeeded"
        }),
        "invoice.paid" => invoice(dice, "paid", true),
        "invoice.payment_failed" => invoice(dice, "open", false),
        "customer.subscription.updated" | "customer.subscription.created" | "customer.subscription.deleted" => {
            let status = match event {
                "customer.subscription.deleted" => "canceled",
                "customer.subscription.created" => "active",
                _ => *dice.pick(&["active", "active", "past_due"]),
            };
            json!({
                "id": subscription_id, "object": "subscription", "billing_cycle_anchor": at - 86_400 * 12,
                "cancel_at_period_end": event == "customer.subscription.updated" && dice.chance(30),
                "collection_method": "charge_automatically", "created": at - 86_400 * 40, "currency": "usd",
                "customer": customer_id, "default_payment_method": format!("pm_1Q{}", dice.alnum(22)),
                "items": {
                    "object": "list", "has_more": false, "total_count": 1,
                    "data": [{
                        "id": format!("si_{}", dice.alnum(14)), "object": "subscription_item",
                        "current_period_end": period_end, "current_period_start": at,
                        "price": {
                            "id": price, "object": "price", "active": true, "currency": "usd", "nickname": plan,
                            "product": "prod_RbQx4mT2wJkLn8", "recurring": { "interval": if amount > 10_000 { "year" } else { "month" }, "interval_count": 1 },
                            "type": "recurring", "unit_amount": amount
                        },
                        "quantity": 1
                    }]
                },
                "latest_invoice": invoice_id, "livemode": false, "metadata": { "plan": plan }, "status": status
            })
        }
        "charge.refunded" => json!({
            "id": charge_id, "object": "charge", "amount": amount, "amount_captured": amount, "amount_refunded": amount,
            "billing_details": { "address": address, "email": customer.email(), "name": customer.name(), "phone": null },
            "captured": true, "created": at - 86_400 * 3, "currency": "usd", "customer": customer_id, "livemode": false,
            "paid": true, "payment_intent": intent_id,
            "payment_method_details": { "card": { "brand": "visa", "exp_month": 8, "exp_year": 2029, "funding": "credit", "last4": "4242" }, "type": "card" },
            "receipt_url": format!("https://pay.stripe.com/receipts/payment/test_{}", dice.alnum(60)),
            "refunded": true, "status": "succeeded"
        }),
        _ => json!({
            "id": customer_id, "object": "customer", "address": address, "balance": 0, "created": at,
            "currency": null, "email": customer.email(), "invoice_prefix": dice.alnum(8).to_uppercase(),
            "livemode": false, "metadata": { "clerk_user_id": format!("user_2{}", dice.alnum(26)) },
            "name": customer.name(), "preferred_locales": ["en-US"], "tax_exempt": "none"
        }),
    };

    let mut data = json!({ "object": object });
    if event == "customer.subscription.updated" {
        data["previous_attributes"] = json!({ "cancel_at_period_end": false, "status": "active" });
    }
    let body = json!({
        "id": format!("evt_1Q{}", dice.alnum(22)),
        "object": "event",
        "api_version": "2025-09-30.clover",
        "created": at,
        "data": data,
        "livemode": false,
        "pending_webhooks": 2,
        "request": { "id": format!("req_{}", dice.alnum(14)), "idempotency_key": dice.uuid() },
        "type": event,
    });
    let body = to_bytes(&body);
    let signature = hex::encode(mac(STRIPE_SECRET.as_bytes(), &[at.to_string().as_bytes(), b".", &body]));

    Payload {
        headers: headers(
            &[
                ("accept", "*/*; q=0.5, application/xml"),
                ("cache-control", "no-cache"),
                ("content-type", "application/json; charset=utf-8"),
                ("user-agent", "Stripe/1.0 (+https://stripe.com/docs/webhooks)"),
            ],
            vec![("stripe-signature", format!("t={at},v1={signature}"))],
            &body,
        ),
        body,
    }
}

pub fn github(dice: &mut Dice, event: &str, at: i64) -> Payload {
    let (login, user_id) = *dice.pick(&GITHUB_USERS);
    let sender = json!({
        "login": login, "id": user_id, "node_id": format!("MDQ6VXNlcj{}", dice.alnum(8)),
        "avatar_url": format!("https://avatars.githubusercontent.com/u/{user_id}?v=4"),
        "html_url": format!("https://github.com/{login}"), "type": "User", "site_admin": false
    });
    let repository = json!({
        "id": 812_446_093, "node_id": "R_kgDOMG1bjQ", "name": "storefront", "full_name": REPOSITORY, "private": true,
        "owner": { "login": "fernbrook", "id": 160_334_871, "type": "Organization", "html_url": "https://github.com/fernbrook" },
        "html_url": format!("https://github.com/{REPOSITORY}"), "description": "Fernbrook Goods storefront and club checkout",
        "fork": false, "url": format!("https://api.github.com/repos/{REPOSITORY}"), "created_at": "2024-06-11T15:02:41Z",
        "pushed_at": iso(at), "default_branch": "main", "language": "TypeScript", "visibility": "private",
        "open_issues_count": 14, "topics": ["ecommerce", "shopify", "stripe"]
    });
    let organization =
        json!({ "login": "fernbrook", "id": 160_334_871, "url": "https://api.github.com/orgs/fernbrook" });
    let branch = *dice.pick(&BRANCHES);
    let sha = dice.hex(40);
    let message = *dice.pick(&COMMIT_MESSAGES);

    let body = match event {
        "push" => {
            let commits: Vec<Value> = (0..dice.between(1, 3))
                .map(|index| {
                    let id = if index == 0 { sha.clone() } else { dice.hex(40) };
                    json!({
                        "id": id, "tree_id": dice.hex(40), "distinct": true,
                        "message": if index == 0 { message } else { *dice.pick(&COMMIT_MESSAGES) },
                        "timestamp": iso(at - index * 600),
                        "url": format!("https://github.com/{REPOSITORY}/commit/{id}"),
                        "author": { "name": login, "email": format!("{user_id}+{login}@users.noreply.github.com"), "username": login },
                        "added": [], "removed": [], "modified": ["src/cart/totals.ts", "src/cart/totals.test.ts"]
                    })
                })
                .collect();
            json!({
                "ref": format!("refs/heads/{branch}"), "before": dice.hex(40), "after": sha, "created": false, "deleted": false,
                "forced": false, "base_ref": null, "compare": format!("https://github.com/{REPOSITORY}/compare/{}...{}", &dice.hex(12), &sha[..12]),
                "head_commit": commits[0].clone(), "commits": commits,
                "pusher": { "name": login, "email": format!("{user_id}+{login}@users.noreply.github.com") },
                "repository": repository, "organization": organization, "sender": sender
            })
        }
        "pull_request" => {
            let number = dice.between(310, 360);
            let action = *dice.pick(&["opened", "synchronize", "closed", "ready_for_review"]);
            json!({
                "action": action, "number": number,
                "pull_request": {
                    "id": dice.digits(10), "number": number, "state": if action == "closed" { "closed" } else { "open" },
                    "title": message, "user": sender.clone(), "body": "Small change, covered by the cart tests.",
                    "html_url": format!("https://github.com/{REPOSITORY}/pull/{number}"), "draft": false,
                    "head": { "ref": branch, "sha": sha, "label": format!("fernbrook:{branch}") },
                    "base": { "ref": "main", "sha": dice.hex(40), "label": "fernbrook:main" },
                    "merged": action == "closed", "commits": dice.between(1, 6), "additions": dice.between(4, 180),
                    "deletions": dice.between(0, 60), "changed_files": dice.between(1, 9),
                    "created_at": iso(at - 7200), "updated_at": iso(at)
                },
                "repository": repository, "organization": organization, "sender": sender
            })
        }
        "workflow_run" => {
            let conclusion = if dice.chance(15) { "failure" } else { "success" };
            let run_id = dice.digits(11);
            json!({
                "action": "completed",
                "workflow_run": {
                    "id": run_id, "name": "CI", "display_title": message, "head_branch": branch, "head_sha": sha,
                    "path": ".github/workflows/ci.yml", "run_number": dice.between(2400, 2600), "event": "push",
                    "status": "completed", "conclusion": conclusion, "workflow_id": 99_412_208,
                    "html_url": format!("https://github.com/{REPOSITORY}/actions/runs/{run_id}"),
                    "run_attempt": 1, "run_started_at": iso(at - 312), "created_at": iso(at - 318), "updated_at": iso(at),
                    "actor": sender.clone(), "triggering_actor": sender.clone()
                },
                "workflow": { "id": 99_412_208, "name": "CI", "path": ".github/workflows/ci.yml", "state": "active" },
                "repository": repository, "organization": organization, "sender": sender
            })
        }
        _ => {
            let tag = format!("v2.{}.{}", dice.between(14, 18), dice.between(0, 4));
            json!({
                "action": "published",
                "release": {
                    "id": dice.digits(9), "tag_name": tag, "target_commitish": "main", "name": tag, "draft": false,
                    "prerelease": false, "author": sender.clone(), "created_at": iso(at - 900), "published_at": iso(at),
                    "html_url": format!("https://github.com/{REPOSITORY}/releases/tag/{tag}"),
                    "body": format!("## What's changed\n\n- {message}\n- {}", dice.pick(&COMMIT_MESSAGES))
                },
                "repository": repository, "organization": organization, "sender": sender
            })
        }
    };
    let body = to_bytes(&body);
    let signature = hex::encode(mac(GITHUB_SECRET.as_bytes(), &[&body]));

    Payload {
        headers: headers(
            &[
                ("accept", "*/*"),
                ("content-type", "application/json"),
                ("x-github-hook-id", "512980334"),
                ("x-github-hook-installation-target-id", "812446093"),
                ("x-github-hook-installation-target-type", "repository"),
            ],
            vec![
                ("user-agent", format!("GitHub-Hookshot/{}", dice.hex(7))),
                ("x-github-delivery", dice.uuid()),
                ("x-github-event", event.to_owned()),
                ("x-hub-signature-256", format!("sha256={signature}")),
            ],
            &body,
        ),
        body,
    }
}

pub fn shopify(dice: &mut Dice, topic: &str, at: i64, order_number: i64) -> Payload {
    let customer = dice.pick(&CUSTOMERS);
    let order_id = 6_120_000_000_000 + order_number * 7919;
    let customer_id = dice.digits(13);
    let street = *dice.pick(&STREETS);
    let address = json!({
        "first_name": customer.first, "last_name": customer.last, "name": customer.name(), "address1": street,
        "address2": null, "city": customer.city, "province": customer.state, "province_code": customer.state,
        "zip": customer.zip, "country": "United States", "country_code": "US", "phone": null, "company": null
    });
    let line_items: Vec<Value> = (0..dice.between(1, 3))
        .map(|_| {
            let (title, variant, sku, price) = *dice.pick(&PRODUCTS);
            let quantity = dice.between(1, 2);
            json!({
                "id": dice.digits(14), "admin_graphql_api_id": format!("gid://shopify/LineItem/{}", dice.digits(14)),
                "title": title, "variant_title": variant, "name": format!("{title} - {variant}"), "sku": sku,
                "quantity": quantity, "price": money(price), "vendor": "Fernbrook Goods", "fulfillment_status": null,
                "product_id": dice.digits(13), "variant_id": dice.digits(14), "requires_shipping": true, "taxable": true,
                "grams": dice.between(180, 1400), "total_discount": "0.00",
                "price_set": { "shop_money": { "amount": money(price), "currency_code": "USD" } }
            })
        })
        .collect();
    let subtotal: i64 = line_items
        .iter()
        .map(|item| {
            let price: f64 = item["price"].as_str().unwrap_or("0").parse().unwrap_or(0.0);
            (price * 100.0).round() as i64 * item["quantity"].as_i64().unwrap_or(1)
        })
        .sum();
    let shipping = if subtotal >= 7500 { 0 } else { 895 };
    let tax = subtotal * 8 / 100;
    let total = subtotal + shipping + tax;
    let shipping_line = dice.digits(13);
    let order = |financial: &str, fulfillment: Value| {
        json!({
            "id": order_id, "admin_graphql_api_id": format!("gid://shopify/Order/{order_id}"),
            "name": format!("#{order_number}"), "order_number": order_number, "number": order_number - 1000,
            "email": customer.email(), "contact_email": customer.email(), "created_at": iso(at - 2), "updated_at": iso(at),
            "processed_at": iso(at - 2), "currency": "USD", "presentment_currency": "USD",
            "financial_status": financial, "fulfillment_status": fulfillment, "confirmed": true, "test": false,
            "subtotal_price": money(subtotal), "total_tax": money(tax), "total_price": money(total),
            "total_discounts": "0.00", "total_line_items_price": money(subtotal), "taxes_included": false,
            "total_weight": weight(&line_items), "source_name": "web", "landing_site": "/collections/kitchen",
            "browser_ip": "198.51.100.24", "buyer_accepts_marketing": false,
            "customer": {
                "id": customer_id, "email": customer.email(), "first_name": customer.first, "last_name": customer.last,
                "state": "enabled", "verified_email": true, "currency": "USD", "tags": "",
                "default_address": address.clone()
            },
            "billing_address": address.clone(), "shipping_address": address.clone(), "line_items": line_items.clone(),
            "shipping_lines": [{
                "id": shipping_line, "title": if shipping == 0 { "Free shipping" } else { "Standard" },
                "price": money(shipping), "code": "Standard", "source": "shopify"
            }],
            "tax_lines": [{ "title": "State tax", "rate": 0.08, "price": money(tax) }],
            "payment_gateway_names": ["shopify_payments"], "tags": "", "note": null
        })
    };

    let body = match topic {
        "orders/create" => order("pending", Value::Null),
        "orders/paid" => order("paid", Value::Null),
        "orders/fulfilled" => order("paid", json!("fulfilled")),
        "fulfillments/create" => json!({
            "id": dice.digits(13), "order_id": order_id, "status": "success", "created_at": iso(at),
            "service": "manual", "updated_at": iso(at), "tracking_company": "USPS",
            "tracking_number": format!("9400 1112 0200 {} {}", dice.digits(4), dice.digits(4)),
            "tracking_numbers": [], "tracking_url": "https://tools.usps.com/go/TrackConfirmAction",
            "shipment_status": null, "location_id": 71_820_345_521_i64, "name": format!("#{order_number}.1"),
            "destination": address, "line_items": line_items
        }),
        "refunds/create" => json!({
            "id": dice.digits(12), "order_id": order_id, "created_at": iso(at), "processed_at": iso(at),
            "note": "Arrived chipped", "restock": false, "user_id": 98_211_605_025_i64,
            "refund_line_items": [{ "id": dice.digits(12), "quantity": 1, "line_item_id": line_items[0]["id"], "line_item": line_items[0], "subtotal": line_items[0]["price"] }],
            "transactions": [{ "id": dice.digits(13), "kind": "refund", "gateway": "shopify_payments", "status": "success", "amount": line_items[0]["price"], "currency": "USD" }]
        }),
        _ => json!({
            "id": dice.digits(13), "inventory_item_id": dice.digits(14), "location_id": 71_820_345_521_i64,
            "available": dice.between(0, 40), "updated_at": iso(at),
            "admin_graphql_api_id": format!("gid://shopify/InventoryLevel/{}", dice.digits(13))
        }),
    };
    let body = to_bytes(&body);
    let signature = BASE64.encode(mac(SHOPIFY_SECRET.as_bytes(), &[&body]));

    Payload {
        headers: headers(
            &[
                ("accept", "*/*"),
                ("content-type", "application/json"),
                ("user-agent", "Shopify-Captain-Hook"),
                ("x-shopify-api-version", "2026-10"),
                ("x-shopify-shop-domain", SHOP),
            ],
            vec![
                ("x-shopify-event-id", dice.uuid()),
                ("x-shopify-hmac-sha256", signature),
                ("x-shopify-topic", topic.to_owned()),
                ("x-shopify-triggered-at", iso(at)),
                ("x-shopify-webhook-id", dice.uuid()),
            ],
            &body,
        ),
        body,
    }
}

pub fn clerk(dice: &mut Dice, event: &str, at: i64) -> Payload {
    let customer = dice.pick(&CUSTOMERS);
    let user_id = format!("user_2{}", dice.alnum(26));
    let data = match event {
        "session.created" => json!({
            "id": format!("sess_2{}", dice.alnum(26)), "object": "session", "client_id": format!("client_2{}", dice.alnum(26)),
            "created_at": at * 1000, "updated_at": at * 1000, "expire_at": (at + 7 * 86_400) * 1000,
            "abandon_at": (at + 30 * 86_400) * 1000, "last_active_at": at * 1000, "status": "active", "user_id": user_id
        }),
        "user.deleted" => json!({ "id": user_id, "object": "user", "deleted": true }),
        _ => json!({
            "id": user_id, "object": "user", "first_name": customer.first, "last_name": customer.last,
            "username": null, "image_url": format!("https://img.clerk.com/{}", dice.alnum(40)), "has_image": false,
            "primary_email_address_id": format!("idn_2{}", dice.alnum(26)),
            "email_addresses": [{
                "id": format!("idn_2{}", dice.alnum(26)), "object": "email_address", "email_address": customer.email(),
                "verification": { "status": "verified", "strategy": "email_code", "attempts": 1, "expire_at": null },
                "linked_to": []
            }],
            "phone_numbers": [], "external_accounts": [], "two_factor_enabled": false, "password_enabled": false,
            "public_metadata": { "club": event == "user.updated" }, "private_metadata": {}, "unsafe_metadata": {},
            "created_at": (at - if event == "user.created" { 0 } else { 86_400 * 20 }) * 1000,
            "updated_at": at * 1000, "last_sign_in_at": at * 1000, "banned": false, "locked": false
        }),
    };
    let body = json!({
        "data": data,
        "event_attributes": {
            "http_request": {
                "client_ip": format!("203.0.113.{}", dice.between(2, 250)),
                "user_agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.4 Safari/605.1.15"
            }
        },
        "instance_id": "ins_2pYqT7nB4dKx1mWc8sRfZ0hLa9E",
        "object": "event",
        "timestamp": at * 1000,
        "type": event,
    });

    svix(dice, &body, at)
}

pub fn resend(dice: &mut Dice, event: &str, at: i64) -> Payload {
    let customer = dice.pick(&CUSTOMERS);
    let order_number = dice.between(1040, 1180);
    let (from, subject) = *dice.pick(&[
        (
            "Fernbrook Goods <orders@fernbrook.example>",
            "Your order #{n} is confirmed",
        ),
        (
            "Fernbrook Goods <orders@fernbrook.example>",
            "Your order #{n} has shipped",
        ),
        (
            "Fernbrook Club <club@fernbrook.example>",
            "Your December box is on its way",
        ),
        ("Fernbrook Goods <hello@fernbrook.example>", "Sign in to Fernbrook"),
    ]);
    let email_id = dice.uuid();
    let mut data = json!({
        "broadcast_id": null,
        "created_at": iso_millis(at - 2),
        "email_id": email_id,
        "from": from,
        "to": [customer.email()],
        "subject": subject.replace("{n}", &order_number.to_string()),
        "tags": { "category": if from.contains("club") { "club" } else { "transactional" } },
    });
    match event {
        "email.clicked" => {
            data["click"] = json!({
                "ipAddress": format!("198.51.100.{}", dice.between(2, 250)),
                "link": format!("https://fernbrook.example/orders/{order_number}?utm_source=email"),
                "timestamp": iso_millis(at),
                "userAgent": "Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148"
            });
        }
        "email.bounced" => {
            data["bounce"] = json!({
                "message": "The recipient's mailbox doesn't exist. Check the address and remove it from your list.",
                "subType": "General",
                "type": "Permanent"
            });
        }
        "email.complained" => {
            data["complaint"] = json!({ "feedbackType": "abuse", "timestamp": iso_millis(at) });
        }
        _ => {}
    }
    let body = json!({ "created_at": iso_millis(at), "data": data, "type": event });

    svix(dice, &body, at)
}

fn svix(dice: &mut Dice, body: &Value, at: i64) -> Payload {
    let body = to_bytes(body);
    let id = format!("msg_2{}", dice.alnum(26));
    let key = BASE64
        .decode(SVIX_SECRET.trim_start_matches("whsec_"))
        .unwrap_or_default();
    let signature = BASE64.encode(mac(
        &key,
        &[id.as_bytes(), b".", at.to_string().as_bytes(), b".", &body],
    ));

    Payload {
        headers: headers(
            &[
                ("accept", "*/*"),
                ("content-type", "application/json"),
                (
                    "user-agent",
                    "Svix-Webhooks/1.66.0 (sender-Kp4Tn; +https://www.svix.com/http-sender/)",
                ),
            ],
            vec![
                ("svix-id", id),
                ("svix-signature", format!("v1,{signature}")),
                ("svix-timestamp", at.to_string()),
            ],
            &body,
        ),
        body,
    }
}

/// The sender's headers in the order they arrive, the fixed ones first, then a length.
fn headers(fixed: &[(&str, &str)], varying: Vec<(&str, String)>, body: &[u8]) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = fixed
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .chain(varying.into_iter().map(|(name, value)| (name.to_owned(), value)))
        .collect();
    headers.push(("content-length".to_owned(), body.len().to_string()));
    headers.sort();

    headers
}

fn mac(key: &[u8], message: &[&[u8]]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any length");
    for part in message {
        mac.update(part);
    }

    mac.finalize().into_bytes().to_vec()
}

fn to_bytes(body: &Value) -> Vec<u8> {
    serde_json::to_vec(body).unwrap_or_default()
}

fn weight(line_items: &[Value]) -> i64 {
    line_items
        .iter()
        .map(|item| item["grams"].as_i64().unwrap_or(0) * item["quantity"].as_i64().unwrap_or(1))
        .sum()
}

fn money(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn iso(at: i64) -> String {
    Timestamp::from_second(at)
        .map(|at| at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default()
}

fn iso_millis(at: i64) -> String {
    Timestamp::from_second(at)
        .map(|at| at.strftime("%Y-%m-%dT%H:%M:%S.000Z").to_string())
        .unwrap_or_default()
}
