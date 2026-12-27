//! Les lots du MCP sur le document à l'écran (`cahier_mcp::live`) : un pas d'annulation, sans
//! déplacer ni le curseur ni la vue.

use cahier_mcp::live::Session;
use serde_json::Value;

use crate::App;

impl App {
    /// `typing` : la personne a tapé il y a moins de trois secondes ; son bloc est protégé.
    pub fn mcp(&mut self, session: &mut Session, request: &Value, typing: bool) -> Value {
        let mut protected = Vec::new();
        if typing || !self.compose.is_empty() {
            let s = self.editor.selection();
            protected.extend([s.anchor.block.clone(), s.focus.block.clone()]);
        }
        let revision = self.editor.revision();
        let was_math = self.editor.in_equation();
        // Rien à l'écran à préserver quand la requête ne fait que lire.
        let writes = matches!(request["cmd"].as_str(), Some("apply" | "history"));
        let caret = if writes { self.caret_screen() } else { None };
        let answer = session.handle(&mut self.editor, self.path.as_deref(), &protected, request);
        if self.editor.revision() != revision {
            self.follow_context(was_math);
            // Du texte inséré plus haut ne fait pas sauter la page.
            if let (Some(before), Some(after)) = (caret, self.caret_screen()) {
                self.scroll.1 += after.y - before.y;
            }
            self.clamp_scroll();
            if self.nav_results {
                self.run_search();
            }
        }
        answer
    }
}
