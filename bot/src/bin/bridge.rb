# frozen_string_literal: true

# The bridge's helper inside the local site's container: bridge.rs starts it with
# `docker exec -i CONTAINER bundle exec ruby -e THIS`. It reads one JSON request per line
# and answers each with one line of JSON, {"ok": ...} or {"error": "..."}. It does what
# only the site's own code can: accounts and sessions in its database, the setup a game
# drew, and the engine's auto-router, whose route search in the browser is JavaScript.

OUT = $stdout.dup
OUT.sync = true
# anything else the site's code prints must not mix with the answers
$stdout = $stderr

# The site's Ruby is shared with its browser side, which writes JavaScript in backticks and
# %x{}: auto_router.rb defines its route search that way as it loads. In plain Ruby those
# would run as shell commands, so here they do nothing.
module Kernel
  def `(_cmd)
    ''
  end
end

Dir.chdir('/18xx')
$LOAD_PATH.unshift('/18xx/lib')
require 'json'
require 'securerandom'
require 'engine'
require 'engine/auto_router'
LOGGER.level = Logger::WARN

def database
  return if defined?(User)

  require_relative '/18xx/models'
  require_relative '/18xx/models/user'
  require_relative '/18xx/models/session'
end

# An account, verified and past the consent page, made if it is missing and `create` is
# not false, with a new session.
def user(req)
  database
  name = req.fetch('name')
  email = req.fetch('email')
  user = User.by_email(email) || User.where(name: name).first
  raise "there is no account #{name}" if user.nil? && req['create'] == false

  if user.nil?
    user = User.new
    user.name = name
    user.email = email
    user.password = req['password'] || SecureRandom.hex
    user.settings = { 'verified' => true, 'consent' => true, 'notifications' => 'none' }
    user.save
  elsif req['password']
    user.password = req['password']
    user.save
  end
  token = Session.create(token: SecureRandom.hex, user: user, ip: '127.0.0.1').token
  { 'id' => user.id, 'name' => user.name, 'token' => token }
end

def load_game(data, **kwargs)
  game = Engine::Game.load(data, **kwargs)
  raise "the engine cannot replay this game: #{game.exception}" if game.exception

  game
end

# The French major and the teleport private the game drew (G1894::Game#setup).
def setup(req)
  game = load_game(req.fetch('game'), actions: [])
  teleport = game.companies.find { |c| c.value == 50 && !c.closed? }
  { 'major' => game.french_starting_corporation.id, 'teleport' => teleport.id }
end

# The company's run as the UI's Auto button finds it: AutoRouter#path lists each train's
# routes, and the search for the best set of them, JavaScript in the browser
# (Autorouter#find_best_combo), is copied here.
def routes(req)
  game = load_game(req.fetch('game'))
  corporation = game.corporation_by_id(req.fetch('corporation'))
  raise "#{corporation&.name} is not the one to act" unless game.current_entity == corporation

  router = Engine::AutoRouter.new(game)
  trains = game.route_trains(corporation).sort_by(&:price)
  train_routes, path_timeout = router.path(trains, corporation, path_timeout: 30)
  best, route_timeout = best_combo(router, train_routes, Time.now + req.fetch('timeout', 60))
  router.real_revenue(best)
  action = Engine::Action::RunRoutes.new(
    corporation,
    routes: best,
    extra_revenue: game.extra_revenue(corporation, best),
    subsidy: game.routes_subsidy(best),
  )
  {
    'action' => action.to_h.except('id', 'created_at', 'user'),
    'revenue' => game.routes_revenue(best),
    'timed_out' => path_timeout || route_timeout,
  }
end

def best_combo(router, train_routes, deadline)
  # each train's routes, best first, then none; the browser takes the last train first
  lists = train_routes.values.map { |rs| rs + [nil] }.reverse
  return [[], false] if lists.empty?

  @estimate = {}.compare_by_identity
  lists.each { |rs| rs.compact.each { |r| @estimate[r] = r.revenue } }
  @best = 0
  @best_routes = []
  @deadline = deadline
  @timed_out = false
  find_best_combo(router, lists, 0, [], 0, [])
  [@best_routes, @timed_out]
end

def find_best_combo(router, lists, index, combo, estimate, bits)
  lists[index].each do |route|
    return if (@timed_out ||= Time.now > @deadline)

    revenue = estimate
    merged = bits
    if route
      # an overlapping route can never become valid, so its branch is dropped
      next if conflicts?(route.bitfield, bits)

      revenue += @estimate[route]
      merged = merge(route.bitfield, bits)
      combo.push(route)
    end
    if index == lists.size - 1
      if revenue > @best
        real = router.real_revenue(combo)
        if real > @best
          @best = real
          @best_routes = combo.map(&:clone)
        end
      end
    elsif revenue + remaining(lists, index + 1, merged) > @best
      find_best_combo(router, lists, index + 1, combo, revenue, merged)
    end
    combo.pop if route
  end
end

# An upper bound for the trains still to route: each one's best route that does not
# overlap those already chosen.
def remaining(lists, from, bits)
  lists[from..].sum do |routes|
    routes.compact.reject { |r| conflicts?(r.bitfield, bits) }.map { |r| @estimate[r] }.max || 0
  end
end

def conflicts?(a, b)
  [a.size, b.size].min.times.any? { |i| (a[i] & b[i]) != 0 }
end

def merge(a, b)
  Array.new([a.size, b.size].max) { |i| (a[i] || 0) | (b[i] || 0) }
end

# An action with the automatic actions it sets off, as the UI sends them: needed when a
# player has programmed actions, since the site checks that the two lists agree.
def auto(req)
  game = load_game(req.fetch('game'))
  game.process_action(req.fetch('action'), add_auto_actions: true)
  raise game.exception.to_s if game.exception

  { 'action' => game.raw_actions.last.except('id', 'created_at', 'user') }
end

OUT.puts(JSON.generate({ 'ok' => 'ready' }))
$stdin.each_line do |line|
  req = JSON.parse(line)
  answer =
    case req['op']
    when 'user' then user(req)
    when 'setup' then setup(req)
    when 'routes' then routes(req)
    when 'auto' then auto(req)
    else raise "unknown request #{req['op']}"
    end
  OUT.puts(JSON.generate({ 'ok' => answer }))
rescue StandardError => e
  OUT.puts(JSON.generate({ 'error' => "#{e.class}: #{e.message}" }))
end
