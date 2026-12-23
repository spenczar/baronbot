//! The state text both sides must produce (lib/oracle.rb, Oracle#state).

use std::fmt::Write;

use crate::data::*;
use crate::operating::Ent;
use crate::state::*;

impl State {
    pub fn text(&self, setup: &Setup) -> String {
        let name = |p: usize| setup.players[p].as_str();
        let mut o = String::with_capacity(2048);
        let _ = writeln!(o, "round {}", self.label());
        let _ = writeln!(o, "phase {}", PHASE_NAMES[self.phase as usize]);
        if !self.finished {
            let (who, kind) = self.turn_of();
            let who = match who {
                Ent::Corp(c) => CORP_NAMES[c],
                Ent::Company(co) => COMPANY_NAMES[co],
                Ent::Player(p) => name(p),
            };
            let _ = writeln!(o, "turn {who} {kind}");
        }
        let order: Vec<&str> = (0..self.n())
            .map(|i| name(self.order[i] as usize))
            .collect();
        let _ = writeln!(o, "order {}", order.join(","));
        match self.round {
            Round::Operating => {
                let q: Vec<&str> = (self.entity_index as usize..self.nentities as usize)
                    .map(|i| CORP_NAMES[self.entities[i] as usize])
                    .collect();
                let _ = writeln!(o, "queue {}", q.join(","));
            }
            Round::Stock => {
                let q: Vec<&str> = (0..self.npass_order as usize)
                    .map(|i| name(self.pass_order[i] as usize))
                    .collect();
                let _ = writeln!(o, "passed {}", q.join(","));
            }
            Round::Auction => {}
        }
        let corps = self.sorted_corporations();
        let mut players: Vec<usize> = (0..self.n()).collect();
        players.sort_by_key(|&p| name(p));
        for &p in &players {
            let shares: Vec<String> = corps
                .iter()
                .filter(|&&c| self.num_shares(p, c) > 0)
                .map(|&c| {
                    format!(
                        "{}:{}{}",
                        CORP_NAMES[c],
                        self.num_shares(p, c),
                        if self.owner(c) == Some(p) { "*" } else { "" }
                    )
                })
                .collect();
            let _ = writeln!(
                o,
                "player {} cash={} certs={} worth={} shares={} privates={}",
                name(p),
                self.players[p].cash,
                self.num_certs(p),
                self.worth(p),
                shares.join(","),
                self.company_list(p as u8)
            );
        }
        if self.round == Round::Auction && self.npending_par == 0 {
            let mut cos: Vec<usize> = (0..NCOMPANIES)
                .filter(|&co| self.bids[co].iter().any(|&b| b > 0))
                .collect();
            cos.sort_by_key(|&co| COMPANY_NAMES[co]);
            for co in cos {
                let mut b: Vec<(u16, usize)> = (0..self.n())
                    .filter(|&p| self.bids[co][p] > 0)
                    .map(|p| (self.bids[co][p], p))
                    .collect();
                b.sort();
                let list: Vec<String> = b
                    .iter()
                    .map(|&(x, p)| format!("{}:{}", name(p), x))
                    .collect();
                let _ = writeln!(o, "bids {} {}", COMPANY_NAMES[co], list.join(","));
            }
        }
        for &c in &corps {
            self.corp_line(&mut o, c, &name);
        }
        o.push_str("depot");
        for t in 0..NTRAINS {
            if TRAIN_COUNT[t] == 0 {
                let _ = write!(o, " {}:*", TRAIN_NAMES[t]);
            } else if self.depot[t] > 0 {
                let _ = write!(o, " {}:{}", TRAIN_NAMES[t], self.depot[t]);
            }
        }
        o.push('\n');
        for h in 0..NHEXES {
            self.hex_line(&mut o, h);
        }
        if self.finished {
            let mut ps: Vec<usize> = (0..self.n()).collect();
            ps.sort_by_key(|&p| (-self.worth(p), name(p)));
            let list: Vec<String> = ps
                .iter()
                .map(|&p| format!("{}:{}", name(p), self.worth(p)))
                .collect();
            let _ = writeln!(o, "over {}", list.join(" "));
        }
        o
    }

    /// "SR9", "OR8.1" or "AUCTION" (Table#label).
    pub fn label(&self) -> String {
        match self.round {
            Round::Auction => "AUCTION".into(),
            Round::Stock => format!("SR{}", self.turn),
            Round::Operating => format!("OR{}.{}", self.turn, self.round_num),
        }
    }

    /// Who acts and the kind of decision.
    pub fn turn_of(&self) -> (Ent, &'static str) {
        match self.round {
            Round::Auction => (
                Ent::Player(self.auction_entity()),
                if self.npending_par > 0 {
                    "open"
                } else {
                    "auction"
                },
            ),
            Round::Stock => (Ent::Player(self.stock_entity()), "stock"),
            Round::Operating => self.operating_turn(),
        }
    }

    fn sorted_corporations(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.corporations().collect();
        v.sort_by_key(|&c| CORP_NAMES[c]);
        v
    }

    fn company_list(&self, owner: u8) -> String {
        let mut v: Vec<&str> = (0..NCOMPANIES)
            .filter(|&co| self.companies[co].owner == owner)
            .map(|co| COMPANY_NAMES[co])
            .collect();
        v.sort();
        v.join(",")
    }

    fn corp_line<'a>(&self, o: &mut String, c: usize, name: &dyn Fn(usize) -> &'a str) {
        let k = &self.corps[c];
        if !k.ipoed {
            let _ = writeln!(o, "corp {} unopened", CORP_NAMES[c]);
            return;
        }
        let owner = self.owner(c).map_or("-", name);
        let ipo = k.ipo as u32 + if k.pres == IPO { 2 } else { 0 };
        let mut trains: Vec<&str> = k.trains[..k.ntrains as usize]
            .iter()
            .map(|&t| TRAIN_NAMES[t as usize])
            .collect();
        trains.sort();
        let n = k.ntokens as usize;
        let mut spots: Vec<String> = (0..n)
            .filter(|&i| k.tok_hex[i] != NONE)
            .map(|i| format!("{}.{}", HEX_NAMES[k.tok_hex[i] as usize], k.tok_city[i]))
            .collect();
        spots.sort();
        let left: Vec<String> = (0..n)
            .filter(|&i| k.tok_hex[i] == NONE)
            .map(|i| k.tok_price[i].to_string())
            .collect();
        let _ = writeln!(
            o,
            "corp {} owner={} cash={} price={}@{},{}#{} par={} ipo={} market={} treasury={} floated={} trains={} tokens={} left={} ferry={} privates={}",
            CORP_NAMES[c],
            owner,
            k.cash,
            self.price(c),
            k.row,
            k.col,
            self.space_index(c),
            self.par_price(c),
            ipo,
            k.market,
            k.reserved,
            k.floated as u8,
            trains.join(","),
            spots.join(","),
            left.join(","),
            k.ferry as u8,
            self.company_list(BY_CORP + c as u8)
        );
    }

    fn hex_line(&self, o: &mut String, h: usize) {
        let hs = &self.hexes[h];
        let t = &TILES[hs.tile as usize];
        let toks: Vec<String> = (0..t.cities.len())
            .map(|i| {
                let mut v: Vec<&str> = hs.tokens[i]
                    .iter()
                    .filter(|&&x| x != NONE)
                    .map(|&x| CORP_NAMES[x as usize])
                    .collect();
                v.sort();
                v.join("+")
            })
            .collect();
        if t.color == 0 || (t.preprinted && toks.iter().all(|x| x.is_empty())) {
            return;
        }
        let _ = write!(o, "hex {} ", HEX_NAMES[h]);
        if t.preprinted {
            o.push('-');
        } else {
            let _ = write!(o, "{}/{}", t.name, hs.rot);
        }
        if !toks.is_empty() {
            let list: Vec<&str> = toks
                .iter()
                .map(|x| if x.is_empty() { "." } else { x.as_str() })
                .collect();
            let _ = write!(o, " {}", list.join("|"));
        }
        o.push('\n');
    }
}
