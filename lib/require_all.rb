# frozen_string_literal: true

# Tiny stand-in for the `require_all` gem, so the engine loads with no gems.
# Loads only the 1894 game (and shared code) instead of every title.
ONLY_GAMES = %w[g_1894].freeze unless defined?(ONLY_GAMES)

module Kernel
  def require_rel(path)
    base = File.dirname(caller_locations(1, 1).first.absolute_path)
    files = Dir[File.join(base, path, '**', '*.rb')].sort
    files = [File.join(base, "#{path}.rb")] if files.empty? && File.file?(File.join(base, "#{path}.rb"))
    files.reject! { |f| (m = f[%r{/engine/game/(g_[^/]+)/}, 1]) && !ONLY_GAMES.include?(m) }
    pending = files
    until pending.empty?
      failed = []
      err = nil
      pending.each do |f|
        require f
      rescue NameError => e
        err = e
        failed << f
      end
      raise err if failed.size == pending.size
      pending = failed
    end
  end
end
