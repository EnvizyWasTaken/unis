use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{prelude::*, widgets::*};
use std::{
    env,
    io::{self, Write},
    process::{Command, Stdio},
    time::Duration,
};


/// Copies text to the system clipboard by spawning external tools.
/// This avoids the "ownership loss" issue when the TUI process exits.
fn copy_to_clipboard(text: &str) -> io::Result<()> {
    // Detect if user is on wayland or x11
    let is_wayland = env::var("WAYLAND_DISPLAY").is_ok();

    let (cmd, args) = if is_wayland {
        ("wl-copy", vec![])
    } else {

        ("xclip", vec!["-selection", "clipboard"])
    };


    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("Clipboard tool '{}' not found. Please install it.", cmd),
            )
        })?;


    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }


    child.wait()?;
    Ok(())
}



struct Entry {
    symbol: char,
    name: String,
    hex: String,
}

struct App {
    all_entries: Vec<Entry>,
    filtered_indices: Vec<usize>,
    query: String,
    list_state: ListState,
    should_quit: bool,
}

impl App {
    fn new(entries: Vec<Entry>) -> Self {
        let filtered_indices = (0..entries.len()).collect();
        let mut list_state = ListState::default();
        list_state.select(Some(0));

        Self {
            all_entries: entries,
            filtered_indices,
            query: String::new(),
            list_state,
            should_quit: false,
        }
    }

    fn update_filter(&mut self) {
        let q = self.query.to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();

        self.filtered_indices = self.all_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if words.is_empty() { return true; }
                let name_lower = e.name.to_lowercase();
                words.iter().all(|&w| name_lower.contains(w))
            })
            .map(|(i, _)| i)
            .collect();

        let entries = &self.all_entries;
        self.filtered_indices.sort_by_key(|&i| entries[i].name.len());
        self.list_state.select(Some(0));
    }

    fn selected_entry(&self) -> Option<&Entry> {
        self.list_state.selected()
            .and_then(|i| self.filtered_indices.get(i))
            .map(|&idx| &self.all_entries[idx])
    }
}

fn main() -> io::Result<()> {

    let data = include_str!("../UnicodeData.txt");
    let entries = parse_entries(data);
    let mut app = App::new(entries);

    let mut copied_char: Option<char> = None;


    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;


    while !app.should_quit {
        terminal.draw(|f| ui(f, &mut app))?;

        if event::poll(Duration::from_millis(16))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    match key.code {
                        KeyCode::Char(c) => {
                            app.query.push(c);
                            app.update_filter();
                        }
                        KeyCode::Backspace => {
                            app.query.pop();
                            app.update_filter();
                        }
                        KeyCode::Up => {
                            let i = match app.list_state.selected() {
                                Some(i) => if i == 0 { app.filtered_indices.len().saturating_sub(1) } else { i - 1 },
                                None => 0,
                            };
                            app.list_state.select(Some(i));
                        }
                        KeyCode::Down => {
                            let i = match app.list_state.selected() {
                                Some(i) => if i >= app.filtered_indices.len().saturating_sub(1) { 0 } else { i + 1 },
                                None => 0,
                            };
                            app.list_state.select(Some(i));
                        }
                        KeyCode::Enter => {
                            if let Some(entry) = app.selected_entry() {
                                if copy_to_clipboard(&entry.symbol.to_string()).is_ok() {
                                    copied_char = Some(entry.symbol);
                                    app.should_quit = true;
                                }
                            }
                        }
                        KeyCode::Esc => app.should_quit = true,
                        _ => {}
                    }
                }
            }
        }
    }


    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;

    if let Some(symbol) = copied_char {
        println!("'{}' has been copied to your clipboard!", symbol);
    }

    Ok(())
}

fn ui(f: &mut Frame, app: &mut App) {
    let main_layout = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(1),
    ]).split(f.size());

    // Search Bar
    f.render_widget(
        Paragraph::new(format!(" ❯ {}", app.query))
            .style(Style::default().fg(Color::Cyan))
            .block(Block::bordered()
                .title(" Search Unicode ")
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(Color::DarkGray))),
        main_layout[0],
    );

    let body_chunks = Layout::horizontal([
        Constraint::Percentage(65),
        Constraint::Percentage(35),
    ]).split(main_layout[1]);

    // List
    let items: Vec<ListItem> = app.filtered_indices.iter()
        .map(|&idx| {
            let e = &app.all_entries[idx];
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {} ", e.symbol), Style::default().fg(Color::Yellow).bold()),
                Span::raw(format!(" │ {}", e.name)),
            ]))
        }).collect();

    let list = List::new(items)
        .block(Block::bordered()
            .title(format!(" Results ({}) ", app.filtered_indices.len()))
            .border_type(BorderType::Rounded))
        .highlight_style(Style::default().bg(Color::Indexed(237)).bold())
        .highlight_symbol(" ➜ ");

    f.render_stateful_widget(list, body_chunks[0], &mut app.list_state);

    // Preview
    let preview_block = Block::bordered()
        .title(" Details ")
        .border_type(BorderType::Rounded)
        .padding(Padding::uniform(1));

    if let Some(entry) = app.selected_entry() {
        let inner_preview = preview_block.inner(body_chunks[1]);
        f.render_widget(preview_block, body_chunks[1]);

        let detail_text = vec![
            Line::from(vec![Span::styled("Character", Style::default().dim())]),
            Line::from(Span::styled(format!("  {}  ", entry.symbol), Style::default().fg(Color::Yellow).bold())),
            Line::from(""),
            Line::from(vec![Span::styled("Name:", Style::default().dim())]),
            Line::from(Span::raw(&entry.name).bold()),
            Line::from(""),
            Line::from(vec![Span::styled("Hex: ", Style::default().dim()), Span::raw(format!("U+{}", entry.hex))]),
        ];
        f.render_widget(Paragraph::new(detail_text).wrap(Wrap { trim: true }), inner_preview);
    } else {
        f.render_widget(preview_block, body_chunks[1]);
    }

    // Help
    let help_msg = " ↑/↓: Navigate | ENTER: Copy & Exit | ESC: Quit";
    f.render_widget(
        Paragraph::new(help_msg).style(Style::default().bg(Color::Cyan).fg(Color::Black)),
        main_layout[2],
    );
}

fn parse_entries(data: &str) -> Vec<Entry> {
    data.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(';').collect();
            if parts.len() < 2 || parts[1].starts_with('<') { return None; }
            let hex = parts[0].to_string();
            let codepoint = u32::from_str_radix(&hex, 16).ok()?;
            let symbol = char::from_u32(codepoint)?;
            Some(Entry { symbol, name: parts[1].to_string(), hex })
        })
        .collect()
}
