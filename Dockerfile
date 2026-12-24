# ---- build the frontend ----
FROM node:24-bookworm-slim AS build
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY . .
RUN npm run build

# ---- runtime: API + static frontend + Chromium for the WebGL export ----
FROM node:24-bookworm-slim
ENV NODE_ENV=production \
    PORT=8787 \
    EXPORT_DIR=/data/exports \
    CHROME_PATH=/usr/bin/chromium \
    CHROME_NO_SANDBOX=1

RUN apt-get update \
 && apt-get install -y --no-install-recommends chromium ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /data/exports && chown -R node:node /data

WORKDIR /app
# node_modules includes ffmpeg-static (bundled ffmpeg), esbuild and tsx, which the server uses at runtime
COPY --from=build --chown=node:node /app/node_modules ./node_modules
COPY --from=build --chown=node:node /app/dist ./dist
COPY --chown=node:node package.json ./
COPY --chown=node:node server ./server
COPY --chown=node:node src ./src

USER node
VOLUME /data
EXPOSE 8787
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD node -e "fetch('http://127.0.0.1:'+process.env.PORT+'/api/health').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"
CMD ["node_modules/.bin/tsx", "server/index.ts"]
