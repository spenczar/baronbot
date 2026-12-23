# frozen_string_literal: true

require_relative 'table'

# A player that scores each choice with a formula. The weights below are what
# bin/learn tunes. Money amounts are in F.
class Bot
  WEIGHTS = {
    pay_rate: 0.80,      # chance that another president pays out each OR
    train_rate: 2.5,     # trains bought per OR, sets how soon trains rust
    liability: 0.70,     # share of a company's train shortfall charged to its president
    cash_value: 0.10,    # value kept for each F left in hand (0 = spend everything)
    swap_margin: 25.0,   # gain needed before selling one share to buy another
    cert_value: 60.0,    # worth of one free certificate slot when at the limit
    par_bonus: 1.0,      # scales the estimated value of starting a company
    withhold: 1.0,       # scales the case for withholding to buy a train
    potential: 0.45,     # weight of future-train revenue when laying track
    frontier: 0.35,      # weight of cities the track points toward but does not reach yet
    tempo: 30.0,         # extra gain for any early train purchase, which speeds the game up
    rush: 40.0,          # extra gain for a train purchase that rusts more rival trains than ours
    block: 0.25,         # weight of revenue taken from rivals by track and tokens
    token_gain: 12.0,    # revenue gain needed to pay for a token
    train_gain: 0.8,     # scales the case for buying a train that is not forced
    company_price: 0.8,  # fraction of the top price a company pays for a private
    hurt: 0.6,           # value of knocking down a price that helps rivals more than us
    loot: 0.5            # chance of moving trains or cash between own companies
  }.freeze

  NEW_COMPANY_REVENUE = { 'Yellow' => 60, 'Green' => 120, 'Blue' => 150, 'Brown' => 220, 'Red' => 250, 'Gray' => 250, 'Purple' => 230 }.freeze
  PERMANENT = %w[6 7 D].freeze

  attr_reader :w
  attr_accessor :lays

  # lays: how many tile placements to examine each turn (more = stronger and slower)
  def initialize(weights = {}, rng: Random.new(1), lays: 14, noise: 0.0)
    @w = WEIGHTS.merge(weights.transform_keys(&:to_sym))
    @rng = rng
    @lays = lays
    @noise = noise
  end

  def h(type, ent, **rest)
    { 'type' => type, 'entity' => ent.id, 'entity_type' => ent.player? ? 'player' : 'corporation', **rest.transform_keys(&:to_s) }
  end

  # The next action for whoever must act.
  def choose(table)
    @t = table
    @g = table.game
    @step = @g.round.active_step
    @e = @g.current_entity
    acts = @g.round.actions_for(@e)
    return auction if @g.round.is_a?(Engine::Round::Auction)
    return h('choose', @e, choice: pick_home) if acts.include?('choose')
    return stock(acts) if @g.round.is_a?(Engine::Round::Stock)

    operate(acts)
  end

  def fallback(table)
    e = table.game.current_entity
    acts = table.game.round.actions_for(e)
    return h('pass', e) if acts.include?('pass')

    nil
  end

  def jitter(x) = @noise.zero? ? x : x * (1 + (@noise * ((2 * @rng.rand) - 1)))

  # ---- timing -------------------------------------------------------------

  def last_set_triggered? = @g.instance_variable_get(:@last_or_set_triggered)
  def final_set? = @g.skip_track_and_token

  # operating rounds still to come, counting the current one
  def ors_left
    r = @g.round
    stock = !r.is_a?(Engine::Round::Operating)
    here = stock ? 0 : @g.operating_rounds - r.round_num + 1
    return here if final_set? && !stock
    return 3 if stock && last_set_triggered?
    return here + 3 if last_set_triggered?

    ahead = @g.depot.upcoming.count { |t| t.name != 'D' }
    [here, (ahead / @w[:train_rate]).ceil].max + 3.5
  end

  # operating rounds a train can still run
  def life(train)
    return ors_left unless train.rusts_on

    ahead = 0
    @g.depot.upcoming.each do |t|
      break if t.name == train.rusts_on

      ahead += 1
    end
    [(ahead / @w[:train_rate]) + 0.5, ors_left].min
  end

  # ---- company value ------------------------------------------------------

  def rev(corp, trains = corp.trains)
    return 0 if trains.empty?

    key = [@t.router.object_id, corp.id, trains.map(&:name).sort]
    @revs ||= {}
    @revs.clear if @revs.size > 4000
    @revs[key] ||= @t.router.revenue(corp, trains)
  end

  def potential(corp, stops)
    key = [@t.router.object_id, corp.id, stops, :p]
    @revs ||= {}
    @revs[key] ||= @t.router.potential(corp, stops)
  end

  def next_price = @g.depot.min_depot_price

  # Money the president will probably have to find for trains.
  def shortfall(corp)
    trains = corp.trains
    return 0 if trains.any? { |t| t.rusts_on.nil? }

    span = trains.map { |t| life(t) }.max || 0
    return 0 if span >= ors_left

    price = trains.empty? ? next_price : [next_price, 600].max
    earned = rev(corp) * span * 0.35
    [price - corp.cash - earned, 0].max
  end

  # expected dividends per share, and expected final price
  def outlook(corp, president)
    left = ors_left
    now = rev(corp)
    span = corp.trains.map { |t| life(t) }.max || 0
    later = corp.floated? || corp.cash.positive? ? potential(corp, 6) * 0.85 : NEW_COMPANY_REVENUE[@g.phase.name] * 0.8
    pays = president ? 0.9 : @w[:pay_rate]
    permanent = corp.trains.any? { |t| t.rusts_on.nil? }
    span = left if permanent
    gap = [left - span, 0].max
    ready = shortfall(corp).zero? ? 0.8 : 0.55
    div = ((now * [span, left].min * pays) + (later * gap * pays * ready)) / 10.0
    steps = (pays * [span, left].min) + (pays * ready * gap)
    [div, price_after(corp.share_price, steps - ((left - steps) * 0.8))]
  end

  def price_after(share_price, steps)
    r, c = share_price.coordinates
    m = @g.stock_market.market
    steps.abs.round.times do
      if steps.positive?
        if m[r][c + 1] then c += 1
        elsif r.positive? then r -= 1
        end
      elsif c.positive? then c -= 1
      elsif m[r + 1] then r += 1
      end
    end
    m[r][c].price
  end

  # what one more share is worth by the end of the game, before its price
  def share_worth(corp, player)
    @worth ||= {}
    key = [@g.actions.size, corp.id, player.id]
    @worth.clear if @worth.size > 2000
    @worth[key] ||= begin
      div, final = outlook(corp, corp.owner == player)
      jitter(div + final)
    end
  end

  # ---- stock rounds -------------------------------------------------------

  def buys(player)
    list = []
    @g.corporations.each do |c|
      next unless c.ipoed

      [c.ipo_shares, @g.share_pool.shares_by_corporation[c]].each do |pool|
        s = pool.reject { |x| x.president || !x.buyable }.min_by(&:index)
        next unless s && @step.can_buy?(player, s.to_bundle)

        price = s.price
        takes_over = c.owner != player && c.owner&.player? && player.num_shares_of(c) + 1 > c.owner.num_shares_of(c)
        gain = share_worth(c, player) - price
        gain -= shortfall(c) * @w[:liability] if takes_over
        gain += 40 if c.owner == player && !c.floated?
        list << [gain, price, h('buy_shares', player, shares: [s.id], percent: s.percent), c]
      end
    end
    list
  end

  # [gain from selling, action, corporation, certificates freed]
  def sells(player)
    out = []
    @g.corporations.each do |c|
      have = player.num_shares_of(c)
      next if have.zero? || c.share_price.nil?

      worth = share_worth(c, player)
      @g.bundles_for_corporation(player, c).each do |b|
        next unless @step.can_sell?(player, b)

        n = b.num_shares
        after = drop(c.share_price, n)
        rest = have - n
        gain = b.price - (worth * n) - (rest * (c.share_price.price - after.price) * 0.9)
        others = (@g.players - [player]).map { |q| q.num_shares_of(c) }.max
        gain += (c.share_price.price - after.price) * [others - rest, 0].max * @w[:hurt]
        dumps = c.owner == player && b.presidents_share
        gain += shortfall(c) * @w[:liability] if dumps
        was = certs_of(player, c, have, c.share_price)
        now = certs_of(player, c, rest, after)
        out << [gain, h('sell_shares', player, shares: b.shares.map(&:id), percent: b.percent), c, was - now, b.price]
      end
    end
    out
  end

  def drop(price, steps)
    r, c = price.coordinates
    m = @g.stock_market.market
    steps.times { r += 1 if m[r + 1] && m[r + 1][c] }
    m[r][c]
  end

  def certs_of(player, corp, shares, price)
    return 0 if shares.zero? || price.type == :unlimited

    corp.owner == player && shares >= 2 ? shares - 1 : shares
  end

  def stock(acts)
    pl = @e
    room = @g.cert_limit(pl) - @g.num_certs(pl)
    selling = acts.include?('sell_shares') ? sells(pl) : []
    if room.negative? && selling.any?
      best = selling.max_by { |g, _, _, freed, _| (g + (@w[:cert_value] * [freed, -room].min)) / [freed, 1].max }
      return best[1]
    end

    options = acts.include?('buy_shares') || acts.include?('par') ? buys(pl) : []
    options.concat(pars(pl)) if acts.include?('par')
    keep = @w[:cash_value]
    tight = room > (pl.cash / 80.0) # cash runs out before certificates do
    rank = ->(o) { tight ? o[0] / o[1].to_f : o[0] }
    good = options.select { |g, p, _, _| g > p * keep }
    top = good.max_by(&rank)

    unless @step.bought?
      # dump a company whose train bill is about to land on the president
      dump = selling.select { |s| s[0] > @w[:swap_margin] }.max_by(&:first)
      return dump[1] if dump && (top.nil? || dump[0] > top[0])
    end
    return top[2] if top

    h('pass', pl)
  end

  def pars(player)
    return [] if @g.corporations.any? { |c| c.owner == player && c.ipoed && !c.floated? }

    @g.corporations.filter_map do |c|
      next if c.ipoed || !@g.can_par?(c, player)

      price = @g.par_prices.map(&:price).select { |x| x * 6 <= player.cash }.max
      next unless price

      sp = @g.par_prices.find { |x| x.price == price }
      left = ors_left
      yearly = NEW_COMPANY_REVENUE[@g.phase.name]
      cost = [next_price, 100].max
      wait = (price * 10) >= cost ? 1.2 : 2.5
      run = [left - wait, 0].max
      div = yearly * run * 0.75 / 10.0
      gain = ((div + price_after(sp, (run * 0.75) - wait) - price) * 2 * @w[:par_bonus])
      gain -= [cost - (price * 10), 0].max * @w[:liability]
      [gain, price * 2, h('par', player, corporation: c.id, share_price: sp.id), c]
    end
  end

  def pick_home
    @step.choices.max_by do |ch|
      hex = @g.hex_by_id(ch[/\((\w+)\)/, 1])
      jitter((hex.tile.color == :white ? 0 : hex.tile.cities.map(&:max_revenue).max || 0) + (hex.tile.exits.size * 5))
    end
  end

  def auction
    pl = @e
    if @step.is_a?(Engine::Step::CompanyPendingPar)
      corp = @step.companies_pending_par.first.abilities.flat_map { |a| a.type == :shares ? a.shares : [] }.first.corporation
      price = @step.get_par_prices(pl, corp).max_by(&:price)
      return h('par', pl, corporation: corp.id, share_price: price.id)
    end
    avail = @step.available.to_a
    first = avail.first
    if (c = @step.instance_variable_get(:@auctioning))
      bid = @step.min_bid(c)
      return h('bid', pl, company: c.id, price: bid) if bid <= [private_worth(c), @step.max_bid(pl, c)].min

      return h('pass', pl)
    end
    best = avail.filter_map do |c|
      price = @step.min_bid(c)
      next if price > @step.max_bid(pl, c) || @step.send(:highest_bid, c)&.entity == pl

      [jitter(private_worth(c) - price), c, price]
    end.max_by(&:first)
    return h('bid', pl, company: best[1].id, price: best[2]) if best && best[0].positive?
    return h('bid', pl, company: first.id, price: @step.min_bid(first)) if @step.min_bid(first) <= @step.max_bid(pl, first)

    h('pass', pl)
  end

  def private_worth(c)
    { 'LRC' => 40, 'AR' => 50, 'GLG' => 75, 'SAC' => 75, 'SQG' => 150, 'LS' => 160, 'NMinorS' => 215 }[c.id] || (c.value + 60)
  end

  # ---- operating rounds ---------------------------------------------------

  def operate(acts)
    return emergency_sale if @e.player?

    c = @e
    return h('place_token', c, **split_city) if acts.include?('place_token') && !@step.is_a?(Engine::Step::Token)

    return h('discard_train', c, train: c.trains.min_by { |t| [life(t), t.price] }.id) if acts.include?('discard_train')

    ferry = ferry_marker(c, acts)
    return ferry if ferry

    lon = london_token(c)
    return lon if lon

    if acts.include?('lay_tile') then return track(c) || h('pass', c) end
    if acts.include?('place_token') then return token(c) || h('pass', c) end
    return @t.router.to_action(c, @t.router.best(c)) if acts.include?('run_routes')
    return h('dividend', c, kind: pay?(c) ? 'payout' : 'withhold') if acts.include?('dividend')
    return trains(c, acts) if acts.include?('buy_train')
    return company(c) || h('pass', c) if acts.include?('buy_company')
    return capital(c, acts) || h('pass', c) if (acts & %w[buy_shares sell_shares]).any?

    h('pass', c)
  end

  def split_city
    corp = @step.current_entity
    token = @step.respond_to?(:pending_token) ? @step.pending_token : nil
    hexes = token[:hexes]
    cities = hexes.flat_map { |x| x.tile.cities }
    owner = token[:token].corporation
    best = cities.max_by do |city|
      net = @t.router
      i = net.nodes.index { |n| n.part.equal?(city) }
      free = city.tokens.include?(nil) ? 1 : 0
      reach = i ? net.routes(owner, [7, 99], keep: 1, tokens: ([i] + net.token_nodes(owner)).uniq).first&.revenue.to_i : 0
      jitter(reach + (free * 5))
    end
    @e = corp
    { city: best.id, slot: best.get_slot(owner, cheater: true) || 0, tokener: corp.id }
  end

  def ferry_marker(c, acts)
    return unless acts.include?('special_buy') && @g.can_buy_ferry_marker?(c)

    cost = @g.get_ferry_marker_cost(c)
    limit = c.trains.map { |t| Router.limits(t)[0] }.max || 5
    gain = @t.router.potential(c, limit, ferry: true) - @t.router.potential(c, limit, ferry: false)
    return unless gain * [ors_left - 1, 0].max * 0.6 > cost * 1.2

    h('special_buy', c, description: 'Ferry marker', cost: cost)
  end

  def london_token(c)
    ls = @g.company_by_id('LS')
    return if ls.nil? || ls.closed? || ls.owner != c || c.tokens_by_type.empty?
    return if @g.hex_by_id('A12').tile.cities.first.tokened_by?(c)
    return if @g.abilities(ls, :token, time: 'owning_corp_or_turn').nil?

    { 'type' => 'place_token', 'entity' => 'LS', 'entity_type' => 'company', 'city' => @g.hex_by_id('A12').tile.cities.first.id, 'slot' => 0 }
  end

  # value of the places a company's loose track ends point at
  def growth(net, c)
    ends, stops = net.frontier(c)
    here = stops.map { |i| net.nodes[i].hex.id }
    vals = ends.keys.map do |hex|
      next 0 if here.include?(hex.id)

      t = hex.tile
      base = if t.offboards.any? then 50
             elsif t.cities.any? then t.label ? 40 : 28
             elsif t.towns.any? then 12
             elsif %i[white yellow green].include?(t.color) then 6
             else 1
             end
      base - (t.upgrades.sum(&:cost) / 10.0)
    end
    vals.max(3).sum + (here.uniq.size * 4)
  end

  # tile placements worth pricing: [hex, tile, rotation]
  def lay_options(c, max = @lays)
    allow = @step.get_tile_lay(c) or return []
    done = allow[:cannot_reuse_same_hex] ? @g.round.laid_hexes : []
    reach = @g.graph.connected_hexes(c).reject do |hex, _|
      done.include?(hex) || !(hex.tile.color == :white ? allow[:lay] : allow[:upgrade]) || @step.ability_blocking_hex(c, hex)
    end
    busy = Hash.new(0)
    @t.router.routes(c, [6, 99], keep: 3).each { |r| @t.router.hexes(r).each { |id| busy[id] += 1 } }
    found = []
    order = reach.keys.sort_by { |hex| [-(busy[hex.id] + (hex.tile.cities.any? ? 1 : 0) + (@rng.rand * 1.5)), hex.id] }
    order.each do |hex|
      break if found.size >= max * 3

      cost = hex.tile.upgrades.sum(&:cost)
      next if cost > c.cash

      @step.upgradeable_tiles(c, hex).each do |tile|
        tile.legal_rotations.each { |rot| found << [hex, tile, rot, cost] }
      end
    rescue Engine::GameError
      next
    end
    # keep a spread of hexes: at most four placements each
    found.group_by(&:first).values.flat_map { |v| v.sample(4, random: @rng) }.first(max)
  end

  def track(c)
    return if final_set?

    left = ors_left
    names = c.trains.map(&:name)
    run_now = !names.empty?
    stops = [6, (c.trains.map { |t| Router.limits(t)[0] }.max || 3) + 1].max
    stops = 4 if @g.phase.name == 'Yellow'
    base_now = run_now ? rev(c) : 0
    base_pot = potential(c, stops)
    base_grow = growth(@t.router, c)
    mine = own_fraction(c)
    rivals = rival_companies(c)
    best = nil
    lay_options(c).each do |hex, tile, rot, cost|
      tile.rotate!(rot)
      splits = tile.cities.size > 1 && hex.tile.cities.size == 1 && hex.tile.cities[0].tokened_by?(c)
      (splits ? [{ c => 0 }, { c => 1 }] : [{}]).each do |side|
        net = Router.new(@g, over: { hex => tile }, city_of: side)
        now = run_now ? net.revenue(c, c.trains) - base_now : 0
        pot = net.potential(c, stops) - base_pot
        score = (now * (1 - @w[:potential])) + (pot * @w[:potential])
        score += (growth(net, c) - base_grow) * @w[:frontier] * [left / 8.0, 1].min
        rivals.each { |r, weight| score += (potential(r, 5) - net.potential(r, 5)) * @w[:block] * weight } if tile.cities.any? || score.positive?
        score -= cost / (left * [mine, 0.2].max * 3)
        score = jitter(score)
        best = [score, hex, tile, rot] if best.nil? || score > best[0]
      end
    end
    return if best.nil? || best[0] <= 0.5

    h('lay_tile', c, hex: best[1].id, tile: best[2].id, rotation: best[3])
  end

  def own_fraction(c) = c.owner.num_shares_of(c) / 10.0

  # Companies worth slowing down: those that pay the others more than they pay us.
  def rival_companies(c)
    me = c.owner
    @g.corporations.select { |x| x != c && x.floated? && x.tokens.any?(&:used) }.filter_map do |x|
      them = @g.players.reject { |p| p == me }.map { |p| p.num_shares_of(x) }.max
      weight = (them - me.num_shares_of(x)) / 10.0
      [x, weight] if weight > 0.2
    end.max_by(2, &:last)
  end

  def token(c)
    cost = c.tokens_by_type.first.price
    limit = c.trains.map { |t| Router.limits(t)[0] }.max || 5
    net = @t.router
    base = c.trains.any? ? rev(c) : potential(c, limit)
    base6 = potential(c, 6)
    mine = net.token_nodes(c)
    best = nil
    @g.graph.tokenable_cities(c).each do |city|
      next if %w[A10 A12].include?(city.hex.id)

      i = net.nodes.index { |n| n.part.equal?(city) } or next
      with = mine + [i]
      now = c.trains.any? ? net.revenue(c, c.trains, tokens: with) - base : 0
      pot = net.routes(c, [6, 99], keep: 1, tokens: with).first&.revenue.to_i - base6
      score = [now, pot * 0.7].max
      if city.tokens.count(nil) == 1
        rival_companies(c).each do |r, weight|
          before = potential(r, 6)
          net.nodes[i].tokens << c
          score += (before - net.potential(r, 6)) * @w[:block] * weight
          net.nodes[i].tokens.pop
        end
      end
      score = jitter(score)
      best = [score, city] if best.nil? || score > best[0]
    end
    return if best.nil? || cost > c.cash
    return if best[0] < @w[:token_gain] * (0.4 + (cost / 100.0))
    return if best[0] * ors_left * 0.8 < cost
    # a company saving for a train it must have keeps its cash
    return if c.trains.empty? && c.cash - cost < next_price && c.cash >= next_price

    h('place_token', c, city: best[1].id, slot: best[1].get_slot(c) || 0, tokener: c.id)
  end

  def pay?(c)
    return true if final_set?

    income = @t.game.round.active_step.total_revenue
    short = shortfall(c)
    return true if short.zero?

    held = c.owner.num_shares_of(c)
    up = price_after(c.share_price, 1)
    down = price_after(c.share_price, -1)
    pay = (income * held / 10.0) + ((up - down) * held)
    hold = [income, short].min * @w[:withhold]
    jitter(pay) >= hold
  end

  def trains(c, acts)
    own = c.trains
    depot = @g.depot.min_depot_train
    owner = c.owner
    left = ors_left
    must = @step.must_buy_train?(c)

    # a sister company with a spare train
    sisters = @g.corporations.select { |x| x != c && x.owner == owner && x.trains.size > (x.trains.size > 1 ? 1 : 99) }
    if own.size < @g.train_limit(c) && c.cash.positive? && (own.empty? || own.all?(&:rusts_on))
      spare = sisters.flat_map { |x| x.trains.map { |t| [t, x] } }
      pick = spare.max_by { |t, _| [t.rusts_on ? 0 : 1, life(t), -t.price] }
      if pick && (own.empty? || pick[0].rusts_on.nil?) && @step.buyable_trains(c).include?(pick[0])
        train, seller = pick
        price = @rng.rand < @w[:loot] && shortfall(seller).positive? ? [c.cash, train.price].min : 1
        return h('buy_train', c, train: train.id, price: price, variant: train.name)
      end
    end
    return h('pass', c) unless depot

    # trade in an old train
    ex = @step.discountable_trains_allowed?(c) ? @g.discountable_trains_for(c) : []
    ex.select { |_, _, _, price| price <= c.cash }.each do |old, new, name, price|
      next if own.size > 1 && old.rusts_on.nil?

      gain = train_value(c, own - [old] + [new]) - train_value(c, own)
      next unless gain * @w[:train_gain] > price * 0.45 || (life(old) <= 1.2 && !must && own.size == 1)

      return h('buy_train', c, train: new.id, price: price, variant: name, exchange: old.id) if acts.include?('buy_train')
    end

    return h('pass', c) if own.size >= @g.train_limit(c) && acts.include?('pass')

    if c.cash >= depot.price
      gain = train_value(c, own + [depot]) - train_value(c, own)
      gain += rust_swing(owner, depot) * @w[:rush]
      gain += @w[:tempo] if %w[Yellow Green Blue].include?(@g.phase.name)
      # money left in a treasury at the end is worth nothing, so spare cash is cheap
      spare = c.cash - depot.price >= (own.any? { |t| t.rusts_on.nil? } ? 0 : 600)
      wants = own.empty? || gain * @w[:train_gain] > depot.price * (spare ? 0.15 : 0.6)
      return h('buy_train', c, train: depot.id, price: depot.price, variant: depot.name) if wants || !acts.include?('pass')
    elsif must
      return forced(c, owner, depot)
    end
    _ = left
    acts.include?('pass') ? h('pass', c) : forced(c, owner, depot)
  end

  # Rival trains minus our own that the next depot train would rust.
  def rust_swing(owner, train)
    return 0 unless @g.phase.next_on&.include?(train.name)

    @g.corporations.select(&:floated?).sum do |x|
      n = x.trains.count { |t| t.rusts_on == train.name }
      next 0 if n.zero?

      x.owner == owner ? -n * 1.2 : n
    end
  end

  # dividends a set of trains should bring to the company as a whole
  def train_value(c, set)
    return 0 if set.empty?

    set = set.sort_by { |t| -life(t) }
    total = 0.0
    from = 0.0
    set.map { |t| life(t) }.uniq.sort.each do |till|
      alive = set.select { |t| life(t) >= till }
      total += rev(c, alive.first(2)) * (till - from) if till > from
      from = till
    end
    total
  end

  def forced(c, owner, depot)
    # any train on the table that is cheaper for the president than the depot's
    cheap = @step.buyable_trains(c).select { |t| t.owned_by_corporation? && t.owner.owner == owner && t.owner.trains.size > 1 }.max_by(&:price)
    return h('buy_train', c, train: cheap.id, price: [[c.cash, 1].max, cheap.price].min, variant: cheap.name) if cheap
    return h('buy_train', c, train: depot.id, price: depot.price, variant: depot.name) if c.cash + owner.cash >= depot.price

    emergency_sale(owner) || h('bankrupt', c)
  end

  def emergency_sale(owner = @e)
    out = @g.corporations.flat_map do |c|
      next [] if owner.num_shares_of(c).zero? || c.share_price.nil?

      @g.bundles_for_corporation(owner, c).select { |b| @step.can_sell?(owner, b) }.map do |b|
        [(share_worth(c, owner) * b.num_shares) - b.price, b]
      end
    end
    return if out.empty?

    b = out.min_by(&:first)[1]
    h('sell_shares', owner, shares: b.shares.map(&:id), percent: b.percent)
  end

  def company(c)
    list = @g.purchasable_companies(c).select { |x| x.owner == c.owner && x.min_price <= c.cash }
    x = list.max_by(&:revenue) or return
    return if x.id == 'SQG' && x.revenue.positive? && @w[:company_price] < 0.95

    price = (x.min_price + ((x.max_price(c) - x.min_price) * @w[:company_price])).to_i
    spare = c.cash - (c.trains.empty? || c.trains.all?(&:rusts_on) ? next_price * 0.5 : 0)
    price = [price, spare.to_i].min
    return if price < x.min_price

    h('buy_company', c, company: x.id, price: price)
  end

  def capital(c, acts)
    need = shortfall(c)
    if acts.include?('sell_shares') && (need.positive? || ors_left < 4) && (b = @g.issuable_shares(c).first)
      return h('sell_shares', c, shares: b.shares.map(&:id), percent: b.percent, share_price: 100)
    end
    if acts.include?('buy_shares') && need.zero? && c.cash > next_price && (b = @g.redeemable_shares(c).min_by(&:num_shares))
      return h('buy_shares', c, shares: b.shares.map(&:id), percent: b.percent) if b.price < 80
    end
    nil
  end
end
