# frozen_string_literal: true

require_relative 'oracle'

# Plays odd but legal games, to reach corners of the rules that sensible play avoids.
# A share of moves is random (picked by kind first, so tile lays do not crowd out the
# rest); the bot makes the others, which keeps games moving toward the late phases.
class Explorer
  MIXES = [1.0, 0.5, 0.25, 0.1].freeze

  attr_reader :table, :moves

  def initialize(seed, players: nil, mix: nil)
    @rng = Random.new(seed)
    n = players || (seed % 4 == 3 ? 4 : 3)
    @mix = mix || MIXES[seed % MIXES.size]
    @table = Table.new(%w[A B C D].first(n).each_with_index.to_h { |x, i| [i + 1, x] }, seed: seed)
    @bot = Bot.new({}, rng: Random.new(seed), lays: 6, noise: 0.3)
    @oracle = Oracle.new(@table)
    @moves = []
  end

  # Yields the oracle before each move and the move chosen. Stops at the end or after `max`.
  def play(max: 3000)
    until @table.game.finished || @oracle.stuck? || @moves.size >= max
      list = @oracle.legal
      raise Oracle::Illegal, "nothing legal at #{@table.label}" if list.empty?

      text = pick(list)
      yield @oracle, text, list if block_given?
      @table.play(@oracle.action(text))
      @moves << text
    end
    self
  end

  def pick(list)
    unless @rng.rand < @mix
      t = begin
        @oracle.text(@bot.choose(@table))
      rescue StandardError
        nil
      end
      return t if t && @oracle.legal?(t)
    end
    run = list.keys.find { |k| k.start_with?('run ') }
    return "run #{run[/\d+\z/]}" if run

    kind = list.keys.group_by { |k| k.split.reject { |w| w =~ /\d|\A[A-Z]/ }.first || k }.values.sample(random: @rng)
    key = kind.sample(random: @rng)
    return key unless key =~ /(\d+)\.\.(\d+)\z/

    lo = ::Regexp.last_match(1).to_i
    hi = ::Regexp.last_match(2).to_i
    price = @rng.rand < 0.5 ? lo : @rng.rand(lo..hi)
    price -= (price - lo) % 5 if key.start_with?('bid')
    key.sub(/\d+\.\.\d+\z/, price.to_s)
  end
end
