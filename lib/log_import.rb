# frozen_string_literal: true

require_relative 'boot'
require_relative 'router'

# Rebuilds an 18xx.games action list from the text log copied off the game page.
# Every line the engine prints is compared with the log, so any divergence is caught.
class LogImport
  class Mismatch < StandardError; end
  # lines with no matching engine action
  NOISE = /\A(-- (Enabled|Disabled|Programmed) |• Action)/

  attr_reader :game, :actions, :seed, :made

  def initialize(text, players:)
    @lines = text.lines.map { |l| l.sub(/\A\s*\d*\s*\t/, '').strip.sub(/\A\[\d\d:\d\d\]\s*/, '').strip }
    @lines = @lines.reject { |l| l.empty? || l.match?(NOISE) }
    @players = players
  end

  def names = @players.each_with_index.to_h { |n, i| [i + 1, n] }

  # The random setup (which French major, which teleport company) depends on the seed.
  def find_seed
    head = @lines.first(5).grep(/French major|teleport company/)
    (1..500).find do |seed|
      g = GAME_1894.new(names, id: 1, seed: seed)
      (head - g.log.map { |l| l.message.to_s }).empty?
    end
  end

  # Token choices after a brown upgrade are not in the log. Try them in turn until
  # every later run in the log is possible.
  def import(verbose: false)
    @seed = find_seed
    choices = []
    best = -1
    loop do
      ok = attempt(choices)
      return @game if ok

      if verbose && @fail_at > best
        best = @fail_at
        warn "  stuck at log line #{@fail_at}: #{@lines[@fail_at]} (#{@error}) choices #{@made.inspect}"
      end
      # advance the last choice that still has options
      made = @made
      made.pop while made.any? && made.last[0] + 1 >= made.last[1]
      raise Mismatch, "no consistent replay; furthest line #{best}: #{@lines[best]} (#{@error})" if made.empty?

      choices = made[0..-2].map(&:first) + [made.last[0] + 1]
    end
  end

  def attempt(choices)
    @choices = choices
    @made = []
    @game = GAME_1894.new(names, id: 1, seed: @seed)
    @actions = []
    @pos = 0
    sync!
    while @pos < @lines.size
      return true if @game.finished

      # a player who has already bought and sold ends the turn with no log line
      silent = @game.round.is_a?(Engine::Round::Stock) && player(@lines[@pos][/\A\w+/]) &&
               cur != player(@lines[@pos][/\A\w+/])
      act = silent ? h('pass', cur) : action_for(@lines[@pos])
      raise Mismatch, 'no action for this line' unless act

      before = silent ? -1 : @pos
      @game.process_action(act)
      raise Mismatch, @game.exception.message if @game.exception

      @actions << @game.actions.last.to_h
      sync!
      raise Mismatch, 'engine printed nothing new' if @pos == before
    end
    true
  rescue Mismatch, Engine::GameError, NoMethodError => e
    @fail_at = @pos
    @error = "#{e.class}: #{e.message}"[0, 300]
    false
  end

  # consume log lines the engine has now printed
  def sync!
    @seen ||= {}
    @seen[@game.object_id] ||= 0
    msgs = @game.log.to_a
    msgs[@seen[@game.object_id]..].each do |m|
      msg = m.message.to_s.strip
      next if msg.empty? || msg.match?(NOISE) || msg.start_with?('1894 is currently') || msg.match?(/\A(As the implementation|with the latest|Because of this)/)

      if @lines[@pos] && norm(@lines[@pos]) == norm(msg)
        @pos += 1
      elsif msg.match?(/Paid|beta/)
        next
      else
        raise Mismatch, "engine said #{msg.inspect}, log says #{@lines[@pos].inspect}"
      end
    end
    @seen[@game.object_id] = msgs.size
  end

  def norm(line) = line.gsub(/(\d)\.0\b/, '\1').gsub(/\s+/, ' ').strip

  def cur = @game.current_entity
  def h(type, ent, **rest) = { 'type' => type, 'entity' => ent.id, 'entity_type' => ent.player? ? 'player' : 'corporation', **rest.transform_keys(&:to_s) }
  def player(name) = @game.players.find { |p| p.name == name }
  def corp(name) = @game.corporation_by_id(name)
  def company(name) = @game.companies.find { |c| c.name == name }

  def action_for(line)
    case line
    when /\A(\w+) bids (\d+) F for (.+)\z/, /\A(\w+) buys (.+) for (\d+) F\z/
      return auction(line) if @game.round.is_a?(Engine::Round::Auction)
    when /\A(\w+) passes on /
      return h('pass', player(::Regexp.last_match(1)))
    end
    case line
    when /\A(\w+) pars (\w+) at (\d+) F/
      pl = player($1); c = corp($2); price = $3.to_i
      sp = @game.stock_market.par_prices.find { |x| x.price == price }
      h('par', pl, corporation: c.id, share_price: sp.id)
    when /\A(\w+)'s home location is (\w+)/
      hex = $2
      step = @game.round.active_step
      h('choose', cur, choice: step.choices.find { |x| x.include?("(#{hex})") })
    when /\A(\w+) buys a (\d+)% share of (\w+) from the (IPO|market)/
      pl = player($1); c = corp($3); from = $4
      pool = from == 'market' ? @game.share_pool.shares_by_corporation[c] : c.ipo_shares
      s = pool.reject { |x| x.president || !x.buyable }.min_by(&:index)
      h('buy_shares', pl, shares: [s.id], percent: 10)
    when /\A(\w+) sells (?:a (\d+)% share|(\d+) shares) of (\w+)/
      n = $2 ? $2.to_i / 10 : $3.to_i
      pl = player($1); c = corp($4)
      b = @game.bundles_for_corporation(pl, c).find { |x| x.percent == n * 10 && @game.round.active_step.can_sell?(pl, x) }
      raise Mismatch, "cannot sell #{n} #{c.id}" unless b

      h('sell_shares', pl, shares: b.shares.map(&:id), percent: b.percent)
    when /\A(\w+) redeems a 10% share/
      c = corp($1); s = @game.share_pool.shares_by_corporation[c].first
      h('buy_shares', c, shares: [s.id], percent: 10)
    when /\A(\w+) redeems a (\d+)% share/
      c = corp($1); n = $2.to_i / 10
      h('buy_shares', c, shares: @game.share_pool.shares_by_corporation[c].first(n).map(&:id), percent: n * 10)
    when /\A(\w+) reissues/
      c = corp($1); b = @game.issuable_shares(c).first
      h('sell_shares', c, shares: b.shares.map(&:id), percent: b.percent, share_price: 100)
    when /\A(\w+) (?:spends \d+ F and )?lays tile #(\w+) with rotation (\d) on (\w+)/
      c = corp($1); name = $2; rot = $3.to_i; hex = $4
      t = @game.tiles.find { |x| x.name == name }
      raise Mismatch, "no tile #{name}" unless t

      h('lay_tile', c, hex: hex, tile: t.id, rotation: rot)
    when /\A(\w+) \(LS\) places a token on/
      co = @game.company_by_id('LS')
      city = @game.hex_by_id('A12').tile.cities.first
      { 'type' => 'place_token', 'entity' => co.id, 'entity_type' => 'company', 'city' => city.id, 'slot' => 0 }
    when /\A(\w+) places a token on (\w+)/
      token(corp($1), $2)
    when /\A(\w+) buys a ferry marker for \$(\d+)/
      h('special_buy', corp($1), description: 'Ferry marker', cost: $2.to_i)
    when /\A(\w+) runs a /
      run(corp($1))
    when /\A(\w+) pays out/ then h('dividend', corp($1), kind: 'payout')
    when /\A(\w+) withholds/ then h('dividend', corp($1), kind: 'withhold')
    when /\A(\w+) contributes/
      train(@lines[@pos + 1])
    when /\A(\w+) (buys|exchanges) a (\S+) /
      return train(line) if line =~ /train for/
    when /\A(\w+) buys (.+) from (\w+) for (\d+) F\z/
      h('buy_company', corp($1), company: company($2).id, price: $4.to_i)
    when /\A(\w+) (passes|declines)/
      n = $1
      h('pass', player(n) || corp(n))
    end
  end

  def auction(line)
    if line =~ /\A(\w+) bids (\d+) F for (.+)\z/
      h('bid', player($1), company: company($3).id, price: $2.to_i)
    elsif line =~ /\A(\w+) buys (.+) for (\d+) F\z/
      h('bid', player($1), company: company($2).id, price: $3.to_i)
    end
  end

  def token(c, hex)
    cities = @game.hex_by_id(hex).tile.cities
    city = if cities.one? then cities.first
           else
             i = @choices[@made.size] || 0
             @made << [i, cities.size, "#{c.id}@#{hex}"]
             cities[i]
           end
    h('place_token', c, city: city.id, slot: city.get_slot(c, cheater: true) || 0, tokener: c.id)
  end

  def train(line)
    case line
    when /\A(\w+) buys a (\S+) train for (\d+) F from (.+)\z/
      c = corp($1); name = $2; price = $3.to_i; from = $4
      t = from == 'The Depot' ? @game.depot.depot_trains.find { |x| x.name == name } : corp(from).trains.find { |x| x.name == name }
      h('buy_train', c, train: t.id, price: price, variant: name)
    when /\A(\w+) exchanges a (\S+) for a (\S+) train for (\d+) F/
      c = corp($1); old = $2; name = $3; price = $4.to_i
      t = @game.depot.depot_trains.find { |x| x.name == name }
      h('buy_train', c, train: t.id, price: price, variant: name, exchange: c.trains.find { |x| x.name == old }.id)
    end
  end

  def run(c)
    wanted = []
    i = @pos
    while @lines[i] =~ /\A#{c.id} runs a (\S+) train for (\d+) F: (.+)\z/
      wanted << [$1, $2.to_i, $3.split('-')]
      i += 1
    end
    router = Router.new(@game)
    free = @game.route_trains(c).dup
    lists = wanted.map do |name, rev, hexes|
      t = free.delete_at(free.index { |x| x.name == name })
      found = router.routes(c, Router.limits(t), keep: nil, want: { revenue: rev, hexes: hexes })
      raise Mismatch, "no route #{hexes.join('-')} for #{rev}" if found.empty?

      found.each do |f|
        next if router.hexes(f) == hexes

        f.nodes = f.nodes.reverse
        f.chains = f.chains.reverse.map { |from, ch, rev_| [from, ch, !rev_] }
      end
      [t, found]
    end
    pick = combine(lists) or raise Mismatch, 'routes overlap'
    router.to_action(c, pick)
  end

  def combine(lists, used = 0)
    return [] if lists.empty?

    t, found = lists.first
    found.each do |f|
      next unless (f.mask & used).zero?

      rest = combine(lists[1..], used | f.mask)
      return [[t, f]] + rest if rest
    end
    nil
  end
end
