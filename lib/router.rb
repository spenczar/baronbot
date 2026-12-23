# frozen_string_literal: true

# Route search over the live engine map.
#
# The engine's own auto-router runs only in a browser, so this is a separate search.
# It can also search a map with one tile swapped (`over:`), which lets the bots price a
# tile lay or a blocking move without playing it.
class Router
  Node = Struct.new(:part, :hex, :value, :offboard, :town, :tokens, :slots, :sig)
  Chain = Struct.new(:to, :mask, :hexes)
  Found = Struct.new(:nodes, :chains, :revenue, :mask) # node ids, [[from, chain, reversed]]

  STEP_LIMIT = 25_000

  class << self
    # one bit per hexside
    def side(hex, num)
      @sides ||= {}
      @sides[[hex.id, num]] ||= begin
        nbr = hex.neighbors[num] || hex.all_neighbors[num]
        twin = nbr && @sides[[nbr.id, hex.invert(num)]]
        twin || (1 << ((@bits = (@bits || -1) + 1)))
      end
    end
  end

  attr_reader :truncated, :nodes

  # over: { hex => unplaced tile, already rotated }
  # city_of: { corporation => city index } where that company's token goes on a split tile
  # exact: search everything. The default cuts very long searches short, for speed.
  def initialize(game, over: {}, city_of: {}, exact: false)
    @game = game
    @over = over
    @city_of = city_of
    @truncated = false
    @exact = exact
    build
  end

  def tile(hex) = @over[hex] || hex.tile

  def build
    @nodes = []
    @index = {}
    @entries = {}
    phase = @game.phase
    any_train = @game.depot.trains.first
    @game.hexes.each do |hex|
      t = tile(hex)
      next if t.paths.empty?

      t.nodes.each do |part|
        @index[part] = @nodes.size
        toks, slots = tokens_on(hex, t, part)
        @nodes << Node.new(part, hex, part.route_revenue(phase, any_train), part.offboard?, part.town?, toks, slots,
                           "#{hex.id}-#{part.index}")
      end
      t.paths.each_with_index do |path, i|
        path.edges.each { |e| (@entries[[hex.id, e.num]] ||= []) << [hex, path, (hex.object_id << 6) | i] }
      end
    end
    @chains = Array.new(@nodes.size)
  end

  def tokens_on(hex, t, part)
    return [nil, 0] unless part.city?
    return [part.tokens.compact.map(&:corporation), part.tokens.size] unless @over[hex]

    old = hex.tile.cities
    idx = t.cities.index(part)
    toks = if old.size == t.cities.size
             old[idx].tokens.compact.map(&:corporation)
           else # a city that splits in two
             old.flat_map(&:tokens).compact.map(&:corporation).select.with_index { |c, i| (@city_of[c] || i) == idx }
           end
    [toks, [part.tokens.size, toks.size].max]
  end

  def chains_from(i)
    @chains[i] ||= begin
      node = @nodes[i]
      out = []
      node.part.paths.each do |path|
        edge = path.edges.first
        next if edge.nil? || path.edges.size > 1

        walk(i, node.hex, edge.num, Router.side(node.hex, edge.num), [node.hex.id], [path.object_id], out)
      end
      out
    end
  end

  def walk(start, hex, num, mask, hexes, seen, out)
    other = hex.neighbors[num] or return
    entry = hex.invert(num)
    (@entries[[other.id, entry]] || []).each do |ohex, path, _|
      next if seen.include?(path.object_id)

      if (part = path.nodes.first)
        to = @index[part]
        out << Chain.new(to, mask, hexes + [other.id]) unless to == start
      else
        exit_num = path.edges.find { |e| e.num != entry }&.num or next
        bit = Router.side(ohex, exit_num)
        next unless (mask & bit).zero?

        walk(start, ohex, exit_num, mask | bit, hexes + [other.id], seen + [path.object_id], out)
      end
    end
  end

  # [stops allowed, non-town stops allowed]
  def self.limits(train)
    d = train.distance
    return [[d, 99].min, 99] if d.is_a?(Numeric)

    [d.sum { |x| x['visit'] }, d.find { |x| x['nodes'].include?('city') }['visit']]
  end

  def fits?(ids, limit)
    n = ids.size
    return false if n > limit[0]
    return true if limit[1] >= limit[0]

    towns = ids.count { |i| @nodes[i].town }
    n - towns + [towns - (limit[0] - limit[1]), 0].max <= limit[1]
  end

  def value(ids, bonus)
    sum = 0
    max = 0
    lux = neth = far = false
    london = nil
    ids.each do |i|
      n = @nodes[i]
      v = n.value
      sum += v
      max = v if v > max
      case n.hex.id
      when 'I18' then lux = far = true
      when 'C18' then neth = true
      when 'I2', 'A4' then far = true
      when 'A10' then london = i
      end
    end
    sum += max if lux
    sum += 100 if neth && far
    sum += ids.map { |i| i == london ? 0 : @nodes[i].value }.max if london && bonus
    sum
  end

  def token_nodes(corp)
    @nodes.each_index.select { |i| @nodes[i].tokens&.include?(corp) && @nodes[i].hex.id != 'A12' }
  end

  def blocked?(i, corp)
    n = @nodes[i]
    n.offboard || (n.slots.positive? && n.tokens.size >= n.slots && !n.tokens.include?(corp))
  end

  # Routes for one train, best first.
  def routes(corp, limit, keep: 60, want: nil, ferry: @game.ferry_marker?(corp), tokens: token_nodes(corp))
    bonus = @game.hex_by_id('A12').tile.cities.first.tokened_by?(corp)
    results = {}
    steps = 0
    blocked = {}
    paris = @nodes.each_index.select { |i| @nodes[i].hex.id == 'G6' }
    tokens.each_with_index do |token, ti|
      banned = tokens.first(ti)
      grow = lambda do |front, back, cf, cb, seen, mask, second|
        steps += 1
        if steps > STEP_LIMIT && !@exact
          @truncated = true
          next
        end
        size = seen.size
        if size > 1
          ids = front.reverse
          ids << token
          ids.concat(back)
          if fits?(ids, limit)
            rev = value(ids, bonus)
            if want.nil? || (rev == want[:revenue] && match?(ids, want[:hexes]))
              cur = results[mask]
              results[mask] = Found.new(ids, cf.reverse + cb, rev, mask) if cur.nil? || cur.revenue < rev
            end
          end
        end
        next if size >= limit[0]

        [[front, true], [back, false]].each do |arm, is_front|
          next if is_front && second

          tip = arm.last || token
          unless arm.empty?
            blocked[tip] = blocked?(tip, corp) unless blocked.key?(tip)
            next if blocked[tip]
          end
          chains_from(tip).each do |ch|
            nxt = ch.to
            next unless (ch.mask & mask).zero?
            next if seen.include?(nxt) || banned.include?(nxt)

            hid = @nodes[nxt].hex.id
            next if hid == 'A10' && !ferry
            next if hid == 'G6' && paris.any? { |x| seen.include?(x) }

            if is_front
              grow.call(front + [nxt], back, cf + [[tip, ch, true]], cb, seen + [nxt], mask | ch.mask, false)
            else
              grow.call(front, back + [nxt], cf, cb + [[tip, ch, false]], seen + [nxt], mask | ch.mask, true)
            end
          end
        end
      end
      grow.call([], [], [], [], [token], 0, false)
    end
    list = results.values
    return [list.max_by(&:revenue)].compact if keep == 1

    list.sort_by! { |r| -r.revenue }
    keep ? list.first(keep) : list
  end

  def match?(ids, hexes)
    mine = ids.map { |i| @nodes[i].hex.id }
    mine == hexes || mine.reverse == hexes
  end

  # Where this company's track could grow: the hexes its loose ends point at, and how
  # many stops it already reaches. { hex => true }, stop count
  def frontier(corp)
    ends = {}
    seen = {}
    stops = {}
    todo = token_nodes(corp).map { |i| [:node, i] }
    first = todo.map(&:last)
    until todo.empty?
      kind, a, b = todo.pop
      key = kind == :node ? a : [a.id, b]
      next if seen[key]

      seen[key] = true
      if kind == :node
        stops[a] = true
        next if !first.include?(a) && blocked?(a, corp)

        @nodes[a].part.paths.each { |p| p.edges.each { |e| todo << [:edge, @nodes[a].hex, e.num] } }
      else
        other = a.neighbors[b] or next
        entry = a.invert(b)
        paths = @entries[[other.id, entry]]
        if paths.nil?
          ends[other] = true
        else
          paths.each do |_, path, _|
            part = path.nodes.first
            if part then todo << [:node, @index[part]]
            else path.edges.each { |e| todo << [:edge, other, e.num] if e.num != entry }
            end
          end
        end
      end
    end
    [ends, stops.keys]
  end

  # Best set of routes. Returns [[train, Found], ...].
  def best(corp, trains = @game.route_trains(corp), **opts)
    trains = trains.sort_by { |t| -Router.limits(t)[0] }
    return [] if trains.empty?

    if trains.one?
      top = routes(corp, Router.limits(trains[0]), keep: 1, **opts).first
      return top ? [[trains[0], top]] : []
    end

    lists = trains.map { |t| routes(corp, Router.limits(t), keep: @exact ? nil : 80, **opts) }
    tops = lists.map { |l| l.first&.revenue || 0 }
    best = [0, []]
    pick = lambda do |i, used, total, chosen|
      best = [total, chosen] if total > best[0]
      next if i == trains.size || total + tops[i..].sum <= best[0]

      rest = tops[(i + 1)..].sum
      lists[i].each do |r|
        break if total + r.revenue + rest <= best[0]
        next unless (r.mask & used).zero?

        pick.call(i + 1, used | r.mask, total + r.revenue, chosen + [[trains[i], r]])
      end
      pick.call(i + 1, used, total, chosen)
    end
    pick.call(0, 0, 0, [])
    best[1]
  end

  def revenue(corp, trains = corp.trains, **opts)
    best(corp, trains, **opts).sum { |_, r| r.revenue }
  end

  # What a single train with `stops` stops could earn for this company.
  def potential(corp, stops, **opts)
    routes(corp, [stops, 99], keep: 1, **opts).first&.revenue || 0
  end

  def hexes(found) = found.nodes.map { |i| @nodes[i].hex.id }

  def to_action(corp, set)
    routes = set.map do |train, r|
      conns = r.chains.map do |from, ch, reversed|
        a = @nodes[from].sig
        b = @nodes[ch.to].sig
        reversed ? { 'from' => b, 'hexes' => ch.hexes.reverse, 'to' => a } : { 'from' => a, 'hexes' => ch.hexes, 'to' => b }
      end
      { 'train' => train.id, 'connections' => conns }
    end
    { 'type' => 'run_routes', 'entity' => corp.id, 'entity_type' => 'corporation', 'routes' => routes,
      'extra_revenue' => 0, 'subsidy' => 0 }
  end
end
