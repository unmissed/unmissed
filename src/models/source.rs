use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::str;
use laravel::time::Timestamp;

#[model]
pub struct Source {
    pub id: i64,
    pub name: String,
    pub token: String,
    pub forward_url: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Source {
    pub fn new_token() -> String {
        str::random(32)
    }
}

#[factory(Source)]
pub struct SourceFactory;

impl SourceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Source> {
        create!(Source {
            name: fake.company(),
            token: Source::new_token(),
            forward_url: "https://app.test/webhooks",
        })
    }
}
