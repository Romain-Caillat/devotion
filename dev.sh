#!/bin/bash
# Launch all Devotion services for development
# Usage: ./dev.sh [--no-tauri]

set -e

# Colors
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

# Load .env if exists
if [ ! -f .env ]; then
  echo -e "${YELLOW}No .env file found, copying from .env.example${NC}"
  cp .env.example .env
fi

# Start PostgreSQL
echo -e "${GREEN}Starting PostgreSQL...${NC}"
docker compose up postgres -d --wait

# Start backend
echo -e "${GREEN}Starting Axum backend on :3333...${NC}"
(cd back && cargo run) &
BACK_PID=$!

# Wait for backend to be ready
echo -e "${YELLOW}Waiting for backend...${NC}"
for i in $(seq 1 30); do
  if curl -s http://localhost:3333/api/health > /dev/null 2>&1; then
    echo -e "${GREEN}Backend ready!${NC}"
    break
  fi
  sleep 1
done

if [ "$1" = "--no-tauri" ]; then
  # Frontend only (browser)
  echo -e "${GREEN}Starting Vite dev server on :5173...${NC}"
  (cd front && bun run dev) &
  FRONT_PID=$!
  echo ""
  echo -e "${GREEN}=== Devotion running ===${NC}"
  echo "  Frontend: http://localhost:5173"
  echo "  Backend:  http://localhost:3333"
  echo "  Press Ctrl+C to stop all"
  echo ""
else
  # Tauri (launches Vite automatically)
  echo -e "${GREEN}Starting Tauri desktop app...${NC}"
  (cd src-tauri && cargo tauri dev) &
  TAURI_PID=$!
  echo ""
  echo -e "${GREEN}=== Devotion running ===${NC}"
  echo "  Tauri desktop window should open"
  echo "  Backend: http://localhost:3333"
  echo "  Press Ctrl+C to stop all"
  echo ""
fi

# Cleanup on exit
cleanup() {
  echo -e "\n${YELLOW}Shutting down...${NC}"
  kill $BACK_PID 2>/dev/null
  kill $FRONT_PID 2>/dev/null
  kill $TAURI_PID 2>/dev/null
  docker compose stop postgres
  echo -e "${GREEN}Done.${NC}"
}
trap cleanup EXIT

# Wait for any background process to exit
wait
