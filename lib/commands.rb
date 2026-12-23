# frozen_string_literal: true

require_relative 'runner'

# Turns short text commands ("sell CFOR 4", "lay X19 2 B9") into engine actions, and
# prints positions. Used by bin/play and bin/whatif.
class Commands
  Bad = Class.new(StandardError)

  HELP = <<~TXT
    Stock round    buy CORP [market|ipo]   sell CORP N   par CORP PRICE   home HEX   pass
    Operating      lay TILE ROTATION HEX   token HEX [CITY]   ferry   london
                   run (best routes)   pay   hold
                   train depot   train CORP NAME PRICE   trade NAME (exchange a train)
                   private SYM PRICE   redeem N   reissue   discard NAME   bankrupt
    Auction        bid SYM PRICE   pass
    Looking        show   moves   lays HEX   routes [CORP]   log [N]
    Moving on      bot (bot makes this move)   go LABEL (bots play to SR10, OR9.1, END ...)
                   undo [N]   save FILE   help   quit
  TXT

  attr_reader :table

  def initialize(table) = @table = table

  def game = @table.game
  def step = game.round.active_step
  def ent = game.current_entity

  def corp(name)
    game.corporations.find { |c| c.id.casecmp?(name.to_s) } or raise Bad, "no company called #{name}"
  end

  def h(type, who = ent, **rest)
    { 'type' => type, 'entity' => who.id, 'entity_type' => who.player? ? 'player' : 'corporation', **rest.transform_keys(&:to_s) }
  end

  # text => action hash
  def parse(text)
    word, *a = text.strip.split(/\s+/)
    case word&.downcase
    when 'pass', 'done', 'skip' then h('pass')
    when 'buy' then buy(corp(a[0]), a[1])
    when 'sell'
      c = corp(a[0])
      n = (a[1] || 1).to_i
      who = ent.player? ? ent : ent.owner
      b = game.bundles_for_corporation(who, c).select { |x| x.percent == n * 10 }.find { |x| step.can_sell?(who, x) }
      raise Bad, "#{who.name} cannot sell #{n} #{c.id} now" unless b

      h('sell_shares', who, shares: b.shares.map(&:id), percent: b.percent)
    when 'par'
      c = corp(a[0])
      prices = step.respond_to?(:companies_pending_par) || !step.is_a?(Engine::Step::BuySellParShares) ? game.stock_market.par_prices : game.par_prices
      sp = prices.find { |x| x.price == a[1].to_i } or raise Bad, "par prices: #{prices.map(&:price).join(', ')}"
      h('par', corporation: c.id, share_price: sp.id)
    when 'home'
      ch = step.choices.find { |x| x.include?("(#{a[0].to_s.upcase})") } or raise Bad, "choices: #{step.choices.join(', ')}"
      h('choose', choice: ch)
    when 'bid'
      c = game.companies.find { |x| x.id.casecmp?(a[0].to_s) } or raise Bad, "privates: #{game.companies.reject(&:closed?).map(&:id).join(' ')}"
      h('bid', company: c.id, price: a[1].to_i)
    when 'lay'
      t = game.tiles.find { |x| x.name.casecmp?(a[0].to_s) } or raise Bad, "no ##{a[0]} tile left"
      h('lay_tile', hex: a[2].to_s.upcase, tile: t.id, rotation: a[1].to_i)
    when 'token' then token(a[0].to_s.upcase, a[1])
    when 'ferry' then h('special_buy', description: 'Ferry marker', cost: game.get_ferry_marker_cost(ent))
    when 'london'
      { 'type' => 'place_token', 'entity' => 'LS', 'entity_type' => 'company', 'city' => game.hex_by_id('A12').tile.cities.first.id, 'slot' => 0 }
    when 'run' then @table.router.to_action(ent, @table.router.best(ent))
    when 'pay' then h('dividend', kind: 'payout')
    when 'hold', 'withhold' then h('dividend', kind: 'withhold')
    when 'train' then train(a)
    when 'trade'
      old, new, name, price = game.discountable_trains_for(ent).find { |o, *_| o.name.casecmp?(a[0].to_s) }
      raise Bad, "nothing to trade #{a[0]} for" unless old

      h('buy_train', train: new.id, price: price, variant: name, exchange: old.id)
    when 'private'
      c = game.companies.find { |x| x.id.casecmp?(a[0].to_s) } or raise Bad, 'no such private'
      h('buy_company', company: c.id, price: a[1].to_i)
    when 'redeem'
      n = (a[0] || 1).to_i
      b = game.redeemable_shares(ent).find { |x| x.num_shares == n } or raise Bad, 'cannot redeem that now'
      h('buy_shares', shares: b.shares.map(&:id), percent: b.percent)
    when 'reissue'
      b = game.issuable_shares(ent).first or raise Bad, 'nothing to reissue'
      h('sell_shares', shares: b.shares.map(&:id), percent: b.percent, share_price: 100)
    when 'bankrupt' then h('bankrupt')
    when 'discard'
      t = ent.trains.find { |x| x.name.casecmp?(a[0].to_s) } or raise Bad, "trains: #{ent.trains.map(&:name).join(' ')}"
      h('discard_train', train: t.id)
    else raise Bad, "unknown command #{word.inspect}; try help"
    end
  end

  def buy(c, from)
    pools = { 'ipo' => c.ipo_shares, 'market' => game.share_pool.shares_by_corporation[c] }
    order = from ? [from.downcase] : pools.keys.sort_by { |k| pools[k].map(&:price).min || 9999 }
    s = order.flat_map { |k| pools.fetch(k) { raise Bad, 'say market or ipo' }.reject { |x| x.president || !x.buyable }.first(1) }
             .find { |x| step.can_buy?(ent, x.to_bundle) }
    raise Bad, "#{ent.name} cannot buy #{c.id}#{" from #{from}" if from} now" unless s

    h('buy_shares', shares: [s.id], percent: s.percent)
  end

  def token(hex, city)
    cities = game.hex_by_id(hex)&.tile&.cities or raise Bad, "no city at #{hex}"
    who = step.respond_to?(:pending_token) && step.pending_token[:token] ? step.pending_token[:token].corporation : ent
    if cities.size > 1 && city.nil?
      raise Bad, "#{hex} has #{cities.size} cities; add 1 or 2: " + cities.each_with_index.map { |c, i|
        sides = c.exits.filter_map { |e| c.hex.neighbors[e]&.id }
        "#{i + 1} = toward #{sides.join(' ')} [#{c.tokens.map { |t| t ? t.corporation.id : 'open' }.join(' ')}]"
      }.join('; ')
    end
    c = cities[(city || 1).to_i - 1] or raise Bad, 'no such city'
    h('place_token', city: c.id, slot: c.get_slot(who, cheater: !step.is_a?(Engine::Step::Token)) || 0, tokener: who.id)
  end

  def train(a)
    if a[0].to_s.casecmp?('depot') || a.empty?
      t = game.depot.min_depot_train or raise Bad, 'no trains left'
      return h('buy_train', train: t.id, price: t.price, variant: t.name)
    end
    c = corp(a[0])
    t = c.trains.find { |x| x.name.casecmp?(a[1].to_s) } or raise Bad, "#{c.id} has: #{c.trains.map(&:name).join(' ')}"
    h('buy_train', train: t.id, price: (a[2] || 1).to_i, variant: t.name)
  end

  # ---- printing -----------------------------------------------------------

  def show(io = $stdout)
    g = game
    io.puts
    io.puts "#{@table.label}   phase #{g.phase.name}   next trains #{g.depot.upcoming.map(&:name).tally.map { |k, v| k == 'D' ? 'D' : "#{k}x#{v}" }.join(' ')}"
    live = g.corporations.select(&:ipoed)
    live = (g.round.is_a?(Engine::Round::Operating) ? g.round.entities & live : live.select(&:floated?).sort) | live
    io.puts format('%-11s %6s %6s %6s  %s', 'player', 'cash', 'worth', 'certs', 'shares')
    g.players.each do |p|
      hold = live.filter_map { |c| "#{c.id} #{p.num_shares_of(c)}#{'*' if c.owner == p}" if p.num_shares_of(c).positive? }
      hold += p.companies.map(&:id)
      io.puts format('%-11s %6d %6d %3d/%-2d  %s', p.name, p.cash, g.player_value(p), g.num_certs(p), g.cert_limit(p), hold.join('  '))
    end
    io.puts format('%-6s %5s %5s %4s %4s %4s %6s  %s', 'corp', 'price', 'cash', 'mkt', 'ipo', 'own', 'runs', 'trains')
    live.each do |c|
      own = c.num_ipo_reserved_shares
      io.puts format('%-6s %4d%s %5d %4d %4d %4d %6s  %s', c.id, c.share_price.price, c.share_price.type == :unlimited ? '~' : ' ', c.cash,
                     g.share_pool.num_shares_of(c), c.num_ipo_shares - own, own,
                     c.trains.any? ? @table.router.revenue(c) : '-', c.trains.map(&:name).join(' '))
    end
    turn(io)
  end

  def turn(io = $stdout)
    return io.puts("Game over: #{@table.scores.sort_by { |_, v| -v }.map { |k, v| "#{k} #{v}" }.join(', ')}") if game.finished

    who = ent.player? ? ent.name : "#{ent.name} (#{ent.owner&.name})"
    io.puts "> #{who}: #{step.description}"
  end

  def moves(io = $stdout)
    acts = game.round.actions_for(ent)
    list = []
    if acts.include?('bid')
      step.available.each { |c| list << "bid #{c.id} #{step.min_bid(c)}   (#{c.name}, pays #{c.revenue})" if step.min_bid(c) <= step.max_bid(ent, c) }
    end
    if game.round.is_a?(Engine::Round::Stock)
      game.corporations.each do |c|
        next unless c.ipoed

        %w[ipo market].each { |w| (buy(c, w) && list << "buy #{c.id} #{w}   #{w == 'ipo' ? c.par_price.price : c.share_price.price} F") rescue nil }
        n = game.bundles_for_corporation(ent, c).select { |b| step.can_sell?(ent, b) }.map(&:num_shares).max
        list << "sell #{c.id} 1..#{n}   #{c.share_price.price} F each" if n
      end
      game.corporations.reject(&:ipoed).each { |c| list << "par #{c.id} #{game.par_prices.map(&:price).join('|')}" if acts.include?('par') && game.can_par?(c, ent) }
      list.concat(step.choices.map { |c| "home #{c[/\((\w+)\)/, 1]}   #{c}" }) if acts.include?('choose')
    end
    if ent.corporation?
      list << 'run' if acts.include?('run_routes')
      list << "pay | hold   (#{step.total_revenue} F)" if acts.include?('dividend')
      if acts.include?('lay_tile')
        hexes = game.graph.connected_hexes(ent).keys.select { |x| tiles_for(x).any? }
        list << "lay TILE ROTATION HEX   where: #{hexes.map(&:id).sort.join(' ')}   (see: lays HEX)"
      end
      if step.is_a?(Engine::Step::Token)
        game.graph.tokenable_cities(ent).reject { |c| c.hex.id == 'A10' }.each { |c| list << "token #{c.hex.id}#{" #{c.hex.tile.cities.index(c) + 1}" if c.hex.tile.cities.size > 1}   #{ent.tokens_by_type.first.price} F" }
      elsif acts.include?('place_token')
        list << "token #{step.pending_token[:hexes].map(&:id).join('|')} 1|2"
      end
      list << "ferry   #{game.get_ferry_marker_cost(ent)} F" if acts.include?('special_buy') && game.can_buy_ferry_marker?(ent)
      if acts.include?('buy_train')
        d = game.depot.min_depot_train
        list << "train depot   #{d.name} for #{d.price} F" if d && step.buyable_trains(ent).include?(d)
        game.discountable_trains_for(ent).each { |o, _, n, p| list << "trade #{o.name}   for a #{n}, #{p} F" }
        step.buyable_trains(ent).select(&:owned_by_corporation?).each { |t| list << "train #{t.owner.id} #{t.name} PRICE" }
      end
      ent.trains.map(&:name).uniq.each { |n| list << "discard #{n}" } if acts.include?('discard_train')
      list << 'reissue' if acts.include?('sell_shares') && !step.is_a?(Engine::Step::BuyTrain) && game.issuable_shares(ent).any?
      game.redeemable_shares(ent).each { |b| list << "redeem #{b.num_shares}   #{b.price} F" } if acts.include?('buy_shares')
      game.purchasable_companies(ent).each { |c| list << "private #{c.id} #{c.min_price}..#{c.max_price(ent)}" } if acts.include?('buy_company')
    end
    list << 'pass' if acts.include?('pass')
    io.puts(list.map { |x| "  #{x}" })
  end

  def tiles_for(hex)
    allow = step.get_tile_lay(ent) or return []
    return [] if (allow[:cannot_reuse_same_hex] && game.round.laid_hexes.include?(hex)) || step.ability_blocking_hex(ent, hex)
    return [] unless hex.tile.color == :white ? allow[:lay] : allow[:upgrade]

    step.upgradeable_tiles(ent, hex)
  end

  def lays(id, io = $stdout)
    hex = game.hex_by_id(id.to_s.upcase) or raise Bad, "no hex #{id}"
    raise Bad, 'not laying track now' unless step.respond_to?(:upgradeable_tiles)

    base = @table.router.revenue(ent)
    rows = tiles_for(hex).flat_map do |t|
      t.legal_rotations.map do |r|
        t.rotate!(r)
        sides = t.exits.filter_map { |e| hex.neighbors[e]&.id }
        split = t.cities.size > 1 && hex.tile.cities.size == 1 && hex.tile.cities[0].tokened_by?(ent)
        now = (split ? [0, 1] : [nil]).map { |i| Router.new(game, over: { hex => t }, city_of: i ? { ent => i } : {}).revenue(ent) }.max
        [now, "  lay #{t.name} #{r} #{hex.id}   #{t.color}, exits to #{sides.join(' ')}, company would run #{now}"]
      end
    end
    io.puts "  now #{hex.tile.name}, exits to #{hex.tile.exits.filter_map { |e| hex.neighbors[e]&.id }.join(' ')}; company runs #{base}"
    io.puts(rows.sort_by { |n, _| -n }.map(&:last))
    io.puts '  no legal tile here' if rows.empty?
  end

  def routes(name, io = $stdout)
    (name ? [corp(name)] : game.corporations.select(&:floated?)).each do |c|
      set = @table.router.best(c, c.trains)
      io.puts "  #{c.id}: #{set.empty? ? 'no run' : set.map { |t, r| "#{t.name} #{r.revenue} #{@table.router.hexes(r).join('-')}" }.join(' | ')}"
    end
  end
end
