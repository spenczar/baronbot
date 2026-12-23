# frozen_string_literal: true

require_relative 'runner'

# Tunes Bot weights by self-play. Each round it makes random variations of the current
# champion, plays each one against copies of the champion, and moves toward the
# variations that did best. Same idea as evolution strategies / the cross-entropy method.
class Learner
  attr_reader :champion, :history

  def initialize(start: Bot::WEIGHTS, population: 14, keep: 4, games: 12, spread: 0.35, seed: 1, from: nil, out: nil)
    @champion = start.dup
    @population = population
    @keep = keep
    @games = games
    @spread = spread
    @rng = Random.new(seed)
    @from = from # Tables to start from instead of a fresh game
    @out = out
    @history = []
  end

  def vary(weights)
    weights.to_h do |k, v|
      next [k, v] if @rng.rand < 0.35 # leave some weights alone so effects can be told apart

      u = Math.sqrt(-2 * Math.log(1 - @rng.rand)) * Math.cos(2 * Math::PI * @rng.rand)
      [k, (v * Math.exp(u * @spread)).clamp(0.001, 1000)]
    end
  end

  # One game: the candidate sits in `seat`, everyone else uses `field`.
  # Returns the candidate's margin over the best rival, and whether it won.
  def self.game(candidate, field, seat, seed, from: nil, players: 3)
    if from
      table = from.branch
      names = table.names.values
    else
      names = %w[A B C D].first(players)
      table = Table.new(names.each_with_index.to_h { |n, i| [i + 1, n] }, seed: seed)
    end
    bots = names.each_with_index.to_h do |n, i|
      [n, Bot.new(i == seat ? candidate : field, rng: Random.new((seed * 31) + i), noise: 0.05)]
    end
    done = Runner.play(table, bots)
    mine = done.scores[names[seat]]
    rest = done.scores.reject { |n, _| n == names[seat] }.values
    { 'margin' => mine - rest.max, 'share' => mine / (mine + rest.sum).to_f, 'win' => mine > rest.max ? 1 : 0, 'score' => mine }
  end

  # Mean result of `candidate` against `field`, over every seat. nil for games that broke.
  def self.match(pairs, games:, seed:, from: nil, players: 3)
    seats = from ? from.first.names.size : players
    jobs = pairs.flat_map do |cand, field|
      (0...games).map do |g|
        -> { game(cand, field, g % seats, seed + (g / seats), from: from && from[(g / seats) % from.size], players: seats) }
      end
    end
    results = Runner.parallel(jobs)
    results.each_slice(games).map do |set|
      ok = set.filter_map { |r| r['ok'] }
      n = [ok.size, 1].max.to_f
      { games: ok.size, broke: set.size - ok.size, share: ok.sum { |r| r['share'] } / n, win: ok.sum { |r| r['win'] } / n,
        margin: ok.sum { |r| r['margin'] } / n, score: ok.sum { |r| r['score'] } / n }
    end
  end

  def step(round)
    group = [@champion] + Array.new(@population - 1) { vary(@champion) }
    scores = Learner.match(group.map { |c| [c, @champion] }, games: @games, seed: (round * 1000) + 7, from: @from)
    ranked = group.zip(scores).sort_by { |_, s| -(s[:share] + (0.08 * s[:win])) }
    top = ranked.first(@keep).map(&:first)
    blend = @champion.to_h { |k, _| [k, Math.exp(top.sum { |t| Math.log(t[k]) } / top.size)] }

    # the blend must beat the champion on fresh deals before it replaces it
    check = Learner.match([[blend, @champion], [ranked[0][0], @champion]], games: @games * 3, seed: (round * 1000) + 507, from: @from)
    even = 1.0 / (@from ? @from.first.names.size : 3)
    pick = [blend, ranked[0][0]].zip(check).max_by { |_, s| s[:share] }
    better = pick[1][:share] > even + 0.002
    @champion = pick[0] if better
    line = { round: round, best: ranked[0][1], check: pick[1], replaced: better }
    @history << line
    save if @out
    line
  end

  def save
    File.write(@out, JSON.pretty_generate('weights' => @champion.transform_values { |v| v.round(4) }, 'history' => @history))
  end
end
