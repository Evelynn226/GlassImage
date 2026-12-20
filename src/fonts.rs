pub const VISIBLE: usize = 8;
pub struct Picker {
    names: Vec<String>,
    pub query: String,
    pub matches: Vec<usize>,
    pub selected: usize,
    pub top: usize,
}
impl Picker {
    pub fn new(names: Vec<String>, active: &str) -> Self {
        let selected = names.iter().position(|s| s == active).unwrap_or_default();
        let mut p = Self {
            matches: (0..names.len()).collect(),
            names,
            query: String::new(),
            selected,
            top: 0,
        };
        p.scroll(selected.saturating_sub(3) as isize);
        p
    }
    pub fn name(&self, index: usize) -> Option<&str> {
        self.names
            .get(*self.matches.get(index)?)
            .map(String::as_str)
    }
    pub fn filter(&mut self) {
        let q = self.query.to_lowercase();
        self.matches = (0..self.names.len())
            .filter(|i| self.names[*i].to_lowercase().contains(&q))
            .collect();
        self.top = 0;
        self.selected = 0;
    }
    pub fn scroll(&mut self, delta: isize) {
        self.top = self
            .top
            .saturating_add_signed(delta)
            .min(self.matches.len().saturating_sub(VISIBLE));
        self.selected = self.selected.clamp(self.top, self.top + VISIBLE - 1);
    }
    pub fn navigate(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.matches.len().saturating_sub(1));
        self.top = self
            .top
            .clamp((self.selected + 1).saturating_sub(VISIBLE), self.selected);
    }
}
#[test]
fn font_search_and_navigation() {
    let mut p = Picker::new((0..25).map(|n| format!("Test {n}")).collect(), "Test 24");
    assert_eq!(p.top, 17);
    p.query = "test 1".into();
    p.filter();
    assert_eq!(p.matches.len(), 11);
    p.navigate(12);
    assert_eq!(p.name(p.selected), Some("Test 19"));
    p.query = "missing".into();
    p.filter();
    p.navigate(1);
    assert_eq!(p.name(p.selected), None);
}
