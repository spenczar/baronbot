# frozen_string_literal: true

require_relative 'boot'
require_relative 'router'

# A game in progress: load, branch, play actions, undo. All rules come from the engine.
class Table
  MAP_ACTIONS = %w[lay_tile place_token special_buy buy_train].freeze

  attr_reader :game, :names, :seed

  def self.load(path)
    data = JSON.parse(File.read(path))
    names = data['players'].to_h { |p| [p['id'], p['name']] }
    new(names, seed: data.dig('settings', 'seed'), actions: data['actions'] || [], id: data['id'] || 1)
  end

  def initialize(names, seed: 1, actions: [], id: 1)
    @names = names
    @seed = seed
    @id = id
    @game = GAME_1894.new(names, id: id, seed: seed, actions: actions)
    raise @game.exception if @game.exception

    @router = nil
  end

  def actions = @game.raw_actions.map { |a| a.is_a?(Hash) ? a : a.to_h }

  # Same game, rebuilt from its first `count` actions.
  def branch(count = nil)
    acts = actions
    acts = acts.first(count) if count
    Table.new(@names, seed: @seed, actions: acts, id: @id)
  end

  def play(action)
    @game.process_action(action)
    raise @game.exception if @game.exception

    @router = nil if MAP_ACTIONS.include?(action['type'])
    self
  end

  # shared until the map, tokens or phase change
  def router = @router ||= Router.new(@game)

  # "SR9", "OR8.1", ... for the round now being played
  def label
    r = @game.round
    case r
    when Engine::Round::Auction then 'AUCTION'
    when Engine::Round::Stock then "SR#{@game.turn}"
    else "OR#{@game.turn}.#{r.round_num}"
    end
  end

  # first action of each round and of each company's turn: { "OR8.1" => 512, "OR8.1/CFOR" => 512 }
  def self.index(table)
    acts = table.actions
    t = Table.new(table.names, seed: table.seed)
    marks = {}
    t.game.instance_variable_set(:@loading, true)
    acts.each_with_index do |a, i|
      l = t.label
      marks[l] ||= i
      e = t.game.current_entity
      marks["#{l}/#{e.name}"] ||= i if e
      t.play(a)
    end
    marks['END'] = acts.size
    marks
  end

  def save(path)
    data = {
      'id' => "hs_#{Time.now.to_i}", 'title' => '1894', 'mode' => 'hotseat', 'description' => '1894 lab branch',
      'players' => @names.map { |id, n| { 'id' => id, 'name' => n } }, 'min_players' => 3, 'max_players' => 4,
      'user' => { 'id' => 0, 'name' => 'You' }, 'settings' => { 'seed' => @seed, 'optional_rules' => [] },
      'actions' => actions, 'loaded' => true, 'created_at' => Time.now.to_i, 'updated_at' => Time.now.to_i,
      'status' => @game.finished ? 'finished' : 'active', 'turn' => @game.turn, 'round' => @game.round.name,
      'acting' => @game.finished ? [] : @game.active_players_id, 'result' => @game.result
    }
    File.write(path, JSON.dump(data))
  end

  def scores = @game.players.to_h { |p| [p.name, @game.player_value(p)] }
end
