//! The keyboards of a computer, as its window lists them.

/// A keyboard as a person counts them: something they type on. What one keyboard reports several times is
/// one, and a mouse with keys, or what a program made, is none.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FoundKeyboard {
    /// What the settings file calls it (`[device."1a2b:3c4d"]`). Only the system knows what it means.
    pub id: String,
    /// For a person: "Built-in keyboard", or what the maker calls it.
    pub name: String,
    /// How many with this id are connected; 1 if nobody knows. They are on or off together.
    pub count: usize,
}
