# frozen_string_literal: true

require_relative 'bot'

# Plays a table forward with bots, and runs many games at once in child processes.
module Runner
  module_function

  Stuck = Class.new(StandardError)

  # Play until the game ends or the block returns true. bots: { player name => Bot }
  def play(table, bots, max: 4000, trace: false)
    n = 0
    errors = 0
    until table.game.finished
      return table if block_given? && yield(table)

      n += 1
      raise Stuck, "no end after #{max} actions" if n > max

      ent = table.game.current_entity
      who = ent.player? ? ent : (ent.owner&.player? ? ent.owner : ent.owner&.owner)
      bot = bots[who&.name] || bots.values.first
      size = table.game.raw_actions.size
      act = nil
      begin
        act = bot.choose(table)
        table.play(act)
      rescue Engine::GameError, NoMethodError, ArgumentError => e
        errors += 1
        warn "#{table.label} #{ent.name} #{act.inspect[0, 200]}: #{e.class} #{e.message[0, 160]} #{e.backtrace.first(2).join(' < ') if trace}" if trace
        raise Stuck, "#{table.label} #{ent.name}: #{e.message}" if errors > 60

        # rebuild cleanly, then take the safe option
        table = Table.new(table.names, seed: table.seed, actions: table.actions.first(size))
        safe = bot.fallback(table) or raise Stuck, "#{table.label} #{ent.name}: #{e.message}"
        table.play(safe)
      end
    end
    table
  end

  # Run jobs in parallel child processes; each returns something JSON can hold.
  def parallel(jobs, workers: default_workers)
    results = Array.new(jobs.size)
    queue = jobs.each_with_index.to_a
    running = {}
    until queue.empty? && running.empty?
      while running.size < workers && (item = queue.shift)
        job, i = item
        r, w = IO.pipe
        pid = fork do
          r.close
          out = begin
            { 'ok' => job.call }
          rescue StandardError => e
            { 'error' => "#{e.class}: #{e.message}"[0, 300] }
          end
          w.write(JSON.dump(out))
          w.close
          exit!(0)
        end
        w.close
        running[r] = [pid, i, +'']
      end
      ready, = IO.select(running.keys)
      ready.each do |io|
        chunk = io.read_nonblock(65_536, exception: false)
        if chunk.nil?
          pid, i, buf = running.delete(io)
          Process.wait(pid)
          results[i] = buf.empty? ? { 'error' => 'no output' } : JSON.parse(buf)
          yield i, results[i] if block_given?
        elsif chunk != :wait_readable
          running[io][2] << chunk
        end
      end
    end
    results
  end

  def default_workers = (ENV['WORKERS'] || [Etc.nprocessors, 1].max).to_i
end
require 'etc'
