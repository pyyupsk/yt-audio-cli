#[derive(Clone, Copy)]
pub enum Field {
    Title,
    Artist,
}

#[derive(Default)]
pub struct Tags {
    pub title: String,
    pub artist: String,
}

impl Tags {
    /// The fields that have a value. Writers match on `Field`, so a new field cannot be missed.
    pub fn fields(&self) -> impl Iterator<Item = (Field, &str)> {
        [
            (Field::Title, self.title.as_str()),
            (Field::Artist, self.artist.as_str()),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
    }
}
