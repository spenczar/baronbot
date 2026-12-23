# frozen_string_literal: true

require 'digest'
require_relative 'runner'

# The reference side of the simulator comparison. Describes any position as text, and
# lists every legal move as text. docs/01-simulator.md defines the format; the port must
# produce the same bytes.
class Oracle
  Illegal = Class.new(StandardError)
  KINDS = {
    'WaterfallAuction' => 'auction', 'CompanyPendingPar' => 'open', 'BuySellParShares' => 'stock',
    'RedeemShares' => 'capital', 'Track' => 'track', 'Token' => 'token', 'Route' => 'run', 'Dividend' => 'dividend',
    'BuyTrain' => 'train', 'DiscardTrain' => 'discard', 'BuyCompany' => 'private', 'HomeToken' => 'home_token',
    'UpdateTokens' => 'replace_token', 'SpecialToken' => 'teleport_token'
  }.freeze

  attr_reader :table

  def initialize(table) = @table = table

  def game = @table.game
  def round = game.round
  def step = round.active_step
  def ent = game.current_entity

  # ---- legal moves --------------------------------------------------------

  # { text => action }. A priced move is one entry, "bid LS 95..240"; its action takes the price.
  def legal
    return {} if game.finished || stuck?

    @out = {}
    e = ent
    case (kind = KINDS.fetch(step.class.name.split('::').last))
    when 'auction' then auction(e)
    when 'open'
      c = step.companies_pending_par.first.abilities.select { |a| a.type == :shares }.flat_map(&:shares).first.corporation
      pars(e, c, step.get_par_prices(e, c), 0)
    when 'stock' then stock(e)
    else
      operating(e, kind)
    end
    @out
  end

  # Nord, Ouest and CFOR have two home cities. If both have turned brown before the
  # company first operates, the engine queues one token for both and cannot go on.
  def stuck?
    step.is_a?(Engine::Step::HomeToken) && step.pending_token[:token]&.used
  end

  def add(text, action) = @out[text] = action

  def h(type, who, **rest)
    kind = if who.player? then 'player' elsif who.company? then 'company' else 'corporation' end
    { 'type' => type, 'entity' => who.id, 'entity_type' => kind, **rest.transform_keys(&:to_s) }
  end

  def acts(e) = round.actions_for(e)

  def pass(e) = add('pass', h('pass', e))

  def auction(e)
    live = step.instance_variable_get(:@auctioning)
    (live ? [live] : step.available).each do |c|
      lo = step.min_bid(c)
      hi = step.max_bid(e, c)
      hi = lo if step.may_purchase?(c) && lo <= hi # the first private is bought at its price
      hi -= hi % 5 unless hi == lo
      add("bid #{c.id} #{lo}..#{hi}", h('bid', e, company: c.id)) if lo <= hi
    end
    pass(e)
  end

  def pars(e, c, prices, shares)
    prices.sort_by(&:price).each do |sp|
      add("par #{c.id} #{sp.price}", h('par', e, corporation: c.id, share_price: sp.id)) if sp.price * shares <= e.cash
    end
  end

  def stock(e)
    can = acts(e)
    if can.include?('choose')
      step.choices.each { |x| add("home #{x[/\((\w+)\)/, 1]}", h('choose', e, choice: x)) }
      return
    end
    game.corporations.each do |c|
      next unless c.ipoed

      if can.include?('buy_shares')
        { 'ipo' => c.ipo_shares, 'market' => game.share_pool.shares_by_corporation[c] }.each do |name, pool|
          s = pool.reject { |x| x.president || !x.buyable }.min_by(&:index)
          add("buy #{c.id} #{name}", h('buy_shares', e, shares: [s.id], percent: s.percent)) if s && step.can_buy?(e, s.to_bundle)
        end
      end
      sells(e, c) if can.include?('sell_shares')
    end
    if can.include?('par')
      game.corporations.reject(&:ipoed).each { |c| pars(e, c, game.par_prices, 2) if game.can_par?(c, e) && step.can_buy?(e, c.shares.first&.to_bundle) }
    end
    pass(e) if can.include?('pass')
  end

  def sells(e, c)
    game.bundles_for_corporation(e, c).group_by(&:num_shares).each do |n, list|
      b = list.find { |x| step.can_sell?(e, x) } or next
      add("sell #{c.id} #{n}", h('sell_shares', e, shares: b.shares.map(&:id), percent: b.percent))
    end
  end

  def operating(e, kind)
    can = acts(e)
    # A token waiting for its city comes first. The engine would let a private act here,
    # but a teleport token then takes the waiting one and the game can never continue.
    return replace(kind) if %w[home_token replace_token].include?(kind)

    # moves any time during the company's turn
    add('ferry', h('special_buy', e, description: 'Ferry marker', cost: game.get_ferry_marker_cost(e))) if can.include?('special_buy') && game.can_buy_ferry_marker?(e)
    privates(e) if can.include?('buy_company')
    (e.corporation? ? e.companies : [e]).each { |co| ability(e, co) if co.company? }

    case kind
    when 'capital'
      game.redeemable_shares(e).each { |b| add("redeem #{b.num_shares}", h('buy_shares', e, shares: b.shares.map(&:id), percent: b.percent)) } if can.include?('buy_shares')
      b = can.include?('sell_shares') && game.issuable_shares(e).first
      add('reissue', h('sell_shares', e, shares: b.shares.map(&:id), percent: b.percent, share_price: 100)) if b
    when 'track' then lays(e, step, e.cash).each { |t, a| add(t, a) }
    when 'token' then tokens(e)
    when 'run' then add("run 0..#{best_revenue}", nil)
    when 'dividend'
      add('pay', h('dividend', e, kind: 'payout'))
      add('hold', h('dividend', e, kind: 'withhold'))
    when 'train' then trains(e)
    when 'discard' then e.trains.uniq(&:name).each { |t| add("discard #{t.name}", h('discard_train', e, train: t.id)) }
    end
    pass(e) if can.include?('pass')
  end

  def privates(e)
    game.purchasable_companies(e).each do |c|
      lo = c.min_price
      hi = [c.max_price(e), e.cash].min
      add("private #{c.id} #{lo}..#{hi}", h('buy_company', e, company: c.id)) if lo <= hi
    end
  end

  # tile lays open to `who` through `st`, as { text => action }
  def lays(who, st, cash, prefix: '', extra: 0)
    out = {}
    allow = nil
    if who.corporation?
      allow = st.get_tile_lay(who) or return out
    end
    corp = who.corporation? ? who : who.owner
    game.hexes.each do |hex|
      next unless st.available_hex(who, hex)
      next if st.ability_blocking_hex(who, hex)

      if allow
        next if allow[:cannot_reuse_same_hex] && round.laid_hexes.include?(hex)
        next unless hex.tile.color == :white ? allow[:lay] : allow[:upgrade]
      end
      cost = game.upgrade_cost(hex.tile, hex, corp, corp) + extra
      next if cost > cash

      st.upgradeable_tiles(who, hex).each do |t|
        t.legal_rotations.each do |r|
          next unless track_allowed?(who, st, hex, t, r)

          out["#{prefix}lay #{t.name} #{r} #{hex.id}"] = h('lay_tile', who, hex: hex.id, tile: t.id, rotation: r)
        end
      end
    end
    out
  end

  # Tracker#lay_tile also runs check_track_restrictions!, which legal_rotations does not. On
  # Paris the two disagree (docs/engine-quirks.md), and the engine refuses the lay.
  def track_allowed?(who, st, hex, tile, rotation)
    tile.rotate!(rotation)
    st.check_track_restrictions!(who, hex.tile, tile)
    true
  rescue Engine::GameError
    false
  end

  def tokens(e)
    return unless acts(e).include?('place_token')

    price = e.tokens_by_type.first.price
    return if price > e.cash

    held = game.saved_tokens_hex&.name
    left = game.saved_tokens.size
    game.graph.tokenable_cities(e).each do |city|
      next if city.hex.id == 'A10'
      next if city.hex.name == held && (left == 2 || (left == 1 && city.tile.reservations.any?))
      # The graph's list can be stale (docs/engine-quirks.md), and placing the token checks
      # the city afresh: a reservation added since leaves no slot, and the engine refuses.
      next unless city.tokenable?(e, free: true)

      token_move('', e, city, e)
    end
  end

  def token_move(prefix, who, city, corp, cheat: false)
    i = city.tile.cities.index(city)
    slot = city.get_slot(corp, cheater: cheat) || 0
    add("#{prefix}token #{city.hex.id} #{i}", h('place_token', who, city: city.id, slot: slot, tokener: corp.id))
  end

  # a token that must go back on a tile that has just split, or a home token
  def replace(kind)
    t = step.pending_token[:token]
    corp = t.corporation
    step.pending_token[:hexes].flat_map { |x| x.tile.cities }.each do |city|
      next if kind == 'home_token' && !city.tokenable?(corp, free: true, tokens: [t])

      token_move('', step.current_entity, city, corp, cheat: kind == 'replace_token')
    end
  end

  # LRC's extra yellow tile, the Antwerpen and Liege teleports, and the London token
  def ability(e, co)
    can = acts(co)
    corp = co.owner
    st = round.steps.find { |x| x.is_a?(Engine::Step::SpecialTrack) }
    if can.include?('lay_tile')
      a = st.abilities(co)
      fee = a.type == :tile_lay ? a.cost : 0
      list = lays(co, st, corp.cash, prefix: "#{co.id} ", extra: fee)
      if a.type == :tile_lay
        # the new track has to join the company's own once it is down
        near = game.graph.connected_hexes(corp)
        list = list.select do |_, x|
          tile = game.tile_by_id(x['tile'])
          tile.rotate!(x['rotation'])
          tile.exits.intersect?(near[game.hex_by_id(x['hex'])] || [])
        end
      end
      if a.type == :teleport
        # uses one of the normal lays
        allow = st.get_tile_lay(co)
        list = {} unless allow
        list = list.select { |_, x| game.hex_by_id(x['hex']).tile.color == :white ? allow[:lay] : allow[:upgrade] } if allow
        list = {} if allow && allow[:cannot_reuse_same_hex] && a.hexes.any? { |x| round.laid_hexes.map(&:id).include?(x) }
      end
      list.each { |t, x| add(t, x) }
    end
    if can.include?('place_token')
      hexes = round.teleported == co ? game.abilities(co, :teleport)&.hexes || [] : ['A12']
      hexes.each do |id|
        game.hex_by_id(id).tile.cities.each { |c| token_move("#{co.id} ", co, c, corp) if c.tokenable?(corp, free: true) }
      end
    end
    pass(co) if co == e && can.include?('pass')
  end

  def trains(e)
    can = acts(e)
    must = step.president_may_contribute?(e)
    owner = e.owner
    funds = e.cash + (must ? owner.cash : 0)
    if can.include?('buy_train')
      room = step.room?(e)
      depot = game.depot.min_depot_train
      add('train depot', h('buy_train', e, train: depot.id, price: depot.price, variant: depot.name)) if depot && room && depot.price <= funds
      if step.discountable_trains_allowed?(e)
        game.discountable_trains_for(e).uniq { |o, *_| o.name }.each do |old, new, name, price|
          add("trade #{old.name}", h('buy_train', e, train: new.id, price: price, variant: name, exchange: old.id)) if price <= e.cash
        end
      end
      if room
        step.buyable_trains(e).select(&:owned_by_corporation?).uniq { |t| [t.owner, t.name] }.each do |t|
          lo, hi = step.spend_minmax(e, t)
          hi = [hi, e.cash].min unless must # only a forced purchase may use the president's money
          add("train #{t.owner.id} #{t.name} #{lo}..#{hi}", h('buy_train', e, train: t.id, variant: t.name)) if lo <= hi
        end
      end
    end
    return unless must

    game.corporations.each { |c| sells(owner, c) if c.ipoed }
    add('bankrupt', h('bankrupt', e)) if game.can_go_bankrupt?(owner, e)
  end

  # Turn a move, with its number filled in, into an engine action.
  def action(text)
    all = legal
    return all[text] if all[text]

    stem, n = text.match(/\A(.+) (\d+)\z/)&.captures
    key = stem && all.keys.find { |k| k.start_with?("#{stem} ") && k.include?('..') }
    raise Illegal, "not legal: #{text}" unless key

    lo, hi = key[/\d+\.\.\d+\z/].split('..').map(&:to_i)
    raise Illegal, "#{text}: must be #{lo}..#{hi}" unless n.to_i.between?(lo, hi)
    return run(n.to_i) if stem == 'run'

    all[key].merge('price' => n.to_i)
  end

  def exact_router = Router.new(game, exact: true)
  def best_revenue = exact_router.best(ent).sum { |_, r| r.revenue }

  # Real routes for the best run. For anything less, a stand-in that carries the amount.
  def run(amount)
    r = exact_router
    set = r.best(ent)
    return r.to_action(ent, set) if set.any? && set.sum { |_, x| x.revenue } == amount

    fake = { 'train' => game.route_trains(ent).first.id, 'connections' => [], 'hexes' => [], 'nodes' => [], 'revenue' => amount, 'revenue_str' => '' }
    h('run_routes', ent, routes: amount.zero? ? [] : [fake], extra_revenue: 0, subsidy: 0)
  end

  # ---- engine action => move text -------------------------------------------

  def text(a)
    who = a['entity']
    corp = ->(id) { id.split('_').first }
    case a['type']
    when 'pass' then 'pass'
    when 'bid' then "bid #{a['company']} #{a['price']}"
    when 'par' then "par #{a['corporation']} #{a['share_price'].split(',').first}"
    when 'choose' then "home #{a['choice'][/\((\w+)\)/, 1]}"
    when 'buy_shares'
      return "redeem #{a['shares'].size}" if a['entity_type'] == 'corporation'

      s = game.share_by_id(a['shares'][0])
      "buy #{corp.call(a['shares'][0])} #{s.owner == game.share_pool ? 'market' : 'ipo'}"
    when 'sell_shares' then a['entity_type'] == 'corporation' ? 'reissue' : "sell #{corp.call(a['shares'][0])} #{a['percent'] / 10}"
    when 'lay_tile' then "#{"#{who} " if a['entity_type'] == 'company'}lay #{a['tile'].split('-').first} #{a['rotation']} #{a['hex']}"
    when 'place_token'
      c = game.city_by_id(a['city'])
      "#{"#{who} " if a['entity_type'] == 'company'}token #{c.hex.id} #{c.tile.cities.index(c)}"
    when 'special_buy' then 'ferry'
    when 'run_routes' then "run #{a['routes'].sum { |r| r['revenue'] || 0 }}"
    when 'dividend' then a['kind'] == 'payout' ? 'pay' : 'hold'
    when 'buy_company' then "private #{a['company']} #{a['price']}"
    when 'bankrupt' then 'bankrupt'
    when 'discard_train' then "discard #{game.train_by_id(a['train']).name}"
    when 'buy_train'
      t = game.train_by_id(a['train'])
      if a['exchange'] then "trade #{game.train_by_id(a['exchange']).name}"
      elsif t.owned_by_corporation? then "train #{t.owner.id} #{t.name} #{a['price']}"
      else 'train depot'
      end
    end
  end

  def legal?(text)
    action(text)
    true
  rescue Illegal
    false
  end

  # ---- position => text -----------------------------------------------------

  def state
    g = game
    out = ["round #{@table.label}", "phase #{g.phase.name}"]
    unless g.finished
      k = KINDS.fetch(step.class.name.split('::').last)
      out << "turn #{ent.player? ? ent.name : ent.id} #{k}"
    end
    out << "order #{g.players.map(&:name).join(',')}"
    if round.is_a?(Engine::Round::Operating)
      out << "queue #{round.entities[round.entity_index..].map(&:id).join(',')}"
    elsif round.is_a?(Engine::Round::Stock)
      out << "passed #{round.pass_order.map(&:name).join(',')}"
    end
    g.players.sort_by(&:name).each do |p|
      hold = g.corporations.sort_by(&:id).filter_map { |c| "#{c.id}:#{p.num_shares_of(c)}#{'*' if c.owner == p}" if p.num_shares_of(c).positive? }
      out << "player #{p.name} cash=#{p.cash} certs=#{g.num_certs(p)} worth=#{g.player_value(p)} shares=#{hold.join(',')} privates=#{p.companies.map(&:id).sort.join(',')}"
    end
    if round.is_a?(Engine::Round::Auction)
      bids = step.instance_variable_get(:@bids) || {}
      bids.select { |c, l| c && l.any? }.sort_by { |c, _| c.id }.each { |c, l| out << "bids #{c.id} #{l.sort_by(&:price).map { |b| "#{b.entity.name}:#{b.price}" }.join(',')}" }
    end
    g.corporations.sort_by(&:id).each { |c| out << corp_line(c) }
    left = g.depot.upcoming.map(&:name).tally
    out << "depot #{left.map { |k, v| "#{k}:#{k == 'D' ? '*' : v}" }.join(' ')}"
    g.hexes.sort_by { |x| [x.id[0], x.id[1..].to_i] }.each { |x| line = hex_line(x) and out << line }
    if g.finished
      out << "over #{g.players.sort_by { |p| [-g.player_value(p), p.name] }.map { |p| "#{p.name}:#{g.player_value(p)}" }.join(' ')}"
    end
    "#{out.join("\n")}\n"
  end

  def corp_line(c)
    return "corp #{c.id} unopened" unless c.ipoed

    sp = c.share_price
    own = c.num_ipo_reserved_shares
    spots = c.tokens.select { |t| t.used && t.city }.map { |t| "#{t.city.hex.id}.#{t.city.tile.cities.index(t.city)}" }.sort
    [
      "corp #{c.id}", "owner=#{c.owner&.player? ? c.owner.name : '-'}", "cash=#{c.cash}",
      "price=#{sp.price}@#{sp.coordinates.join(',')}##{sp.corporations.index(c)}", "par=#{c.par_price.price}",
      "ipo=#{c.num_ipo_shares - own}", "market=#{game.share_pool.num_shares_of(c)}", "treasury=#{own}", "floated=#{c.floated? ? 1 : 0}",
      "trains=#{c.trains.map(&:name).sort.join(',')}", "tokens=#{spots.join(',')}", "left=#{c.tokens.reject(&:used).map(&:price).join(',')}",
      "ferry=#{game.ferry_marker?(c) ? 1 : 0}", "privates=#{c.companies.map(&:id).sort.join(',')}"
    ].join(' ')
  end

  def hex_line(hex)
    t = hex.tile
    toks = t.cities.map { |c| c.tokens.compact.map { |x| x.corporation.id }.sort.join('+') }
    return if t.color == :white || (t.preprinted && toks.all?(&:empty?))

    "hex #{hex.id} #{t.preprinted ? '-' : "#{t.name}/#{t.rotation}"}#{" #{toks.map { |x| x.empty? ? '.' : x }.join('|')}" if t.cities.any?}"
  end

  def legal_text(list = legal) = list.keys.sort.map { |k| "#{k}\n" }.join

  def self.digest(text) = Digest::SHA256.hexdigest(text)[0, 16]
end
