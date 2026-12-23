# frozen_string_literal: true

# Loads the 18xx.games engine (https://github.com/tobymao/18xx) without the web app.
Encoding.default_external = Encoding::UTF_8
ENV['ENGINE_LOG_LEVEL'] ||= '4'
require 'json'
$LOAD_PATH.unshift(__dir__)
ENGINE_DIR = ENV['ENGINE_DIR'] || File.expand_path('../engine', __dir__)
abort "18xx engine not found at #{ENGINE_DIR}. Run ./setup.sh first." unless File.directory?("#{ENGINE_DIR}/lib")
$LOAD_PATH.unshift("#{ENGINE_DIR}/lib")
require 'engine'

GAME_1894 = Engine.game_by_title('1894')
