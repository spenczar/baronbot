# frozen_string_literal: true

require 'zlib'
require_relative 'explorer'

# Reads and writes traces: whole games as moves plus a fingerprint of every position.
module Trace
  module_function

  Game = Struct.new(:name, :players, :setup, :rows)

  def setup_of(game)
    major = game.french_starting_corporation.id
    port = game.companies.find { |c| c.value == 50 && !c.closed? }.id
    "major=#{major} teleport=#{port}"
  end

  def row(oracle, i, move, list = oracle.legal)
    [i, Oracle.digest(oracle.state), Oracle.digest(oracle.legal_text(list)), list.size, move].join(' ')
  end

  def head(name, game, seed) = ["game #{name}", "seed #{seed}", "players #{game.players.map(&:name).join(',')}", "setup #{setup_of(game)}"]

  # one random game as text
  def random(seed, max: 3000)
    e = Explorer.new(seed)
    out = head("random-#{seed}", e.table.game, seed)
    i = -1
    e.play(max: max) { |o, move, list| out << row(o, i += 1, move, list) }
    out << row(Oracle.new(e.table), i + 1, 'end')
    "#{out.join("\n")}\n\n"
  end

  # a finished game from the site as text. seats: name the players A, B, C, D instead of by
  # their user names, which the traces do not need
  def recorded(path, seats: false)
    d = JSON.parse(File.read(path))
    names = d['players'].each_with_index.to_h { |p, i| [p['id'], seats ? 'ABCD'[i] : p['name'].gsub(/\s/, '_')] }
    keep, = GAME_1894.filtered_actions(d['actions'])
    junk = ->(a) { a['type'].match?(/\Aprogram|message|log/) }
    acts = d['actions'].select.with_index { |_, i| keep[i] }.flat_map { |a| [a.except('auto_actions'), *a['auto_actions']] }.reject(&junk)
    table = Table.new(names, seed: d['settings']['seed'], id: d['id'])
    o = Oracle.new(table)
    out = head(File.basename(path, '.json'), table.game, d['settings']['seed'])
    last = acts.size
    acts.each_with_index do |a, i|
      # players can agree to end a game early; that is not a move, so the trace stops there
      if a['type'] == 'end_game'
        last = i
        out << row(o, i, 'end')
        table.play(a)
        break
      end
      raise "#{path}: move #{i} (#{o.text(a)}) is not listed as legal" unless o.legal?(o.text(a))

      out << row(o, i, o.text(a))
      table.play(a)
    end
    raise "#{path}: replay does not match" unless table.game.result.transform_keys(&:to_s) == d['result']

    out << row(o, last, 'end') if last == acts.size
    "#{out.join("\n")}\n\n"
  end

  def open_text(path) = path.end_with?('.gz') ? Zlib::GzipReader.open(path) { |f| f.read.force_encoding('UTF-8') } : File.read(path)
  def write_text(path, text) = path.end_with?('.gz') ? Zlib::GzipWriter.open(path) { |f| f.write(text) } : File.write(path, text)

  def read(path)
    open_text(path).split(/\n\n+/).map do |block|
      lines = block.lines(chomp: true)
      info = lines.first(4).to_h { |l| l.split(' ', 2) }
      Game.new(info['game'], info['players'].split(','), info, lines.drop(4).map { |l| l.split(' ', 5) })
    end
  end

  def table_for(g) = Table.new(g.players.each_with_index.to_h { |n, i| [i + 1, n] }, seed: g.setup['seed'].to_i)

  # Replays a trace (ours or the port's) through the engine. nil if every position agrees.
  def check(g)
    table = table_for(g)
    o = Oracle.new(table)
    return "setup is #{setup_of(table.game)}, trace says #{g.setup['setup']}" unless setup_of(table.game) == g.setup['setup']

    g.rows.each do |i, state, legal, _, move|
      list = o.legal
      return "#{g.name} position #{i}: state differs" unless Oracle.digest(o.state) == state
      return "#{g.name} position #{i}: legal moves differ" unless Oracle.digest(o.legal_text(list)) == legal
      break if move == 'end'

      table.play(o.action(move))
    end
    nil
  end
end
