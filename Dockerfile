# All-in-one distribution image: patched-Valgrind tracer (base) + FastAPI
# backend + built frontend, served by one uvicorn process on :8000.
#
# Two-step build (tracer/Dockerfile stays the single source of truth):
#   docker build -t cpp-tutor-tracer:dev tracer/
#   docker build -t cpp-tutor .
# CI overrides TRACER_IMAGE with a per-arch registry ref because buildx's
# container driver cannot see daemon-local tags.
ARG TRACER_IMAGE=cpp-tutor-tracer:dev

# ── frontend build ───────────────────────────────────────────────
FROM node:20-slim AS frontend
WORKDIR /src
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-fund --no-audit
COPY frontend/ ./
# Empty VITE_API => fetch("/api/trace") relative => same-origin backend.
ENV VITE_API=""
RUN npm run build

# ── final image: tracer base (Ubuntu 24.04) + backend venv + frontend dist ──
FROM ${TRACER_IMAGE}
# The tracer base ships system python3 + python3-venv; the backend gets its own
# venv so pip never touches the system interpreter.
RUN python3 -m venv /opt/venv \
 && /opt/venv/bin/pip install --no-cache-dir \
    "fastapi>=0.110" "uvicorn>=0.29" "pydantic>=2.6"
COPY backend/app /opt/cpp-tutor/app
COPY --from=frontend /src/dist /opt/cpp-tutor/static
ENV CPP_TUTOR_TRACER=local \
    CPP_TUTOR_STATIC=/opt/cpp-tutor/static
WORKDIR /opt/cpp-tutor
# netuser exists in the tracer base and owns /opt/tracer scratch space.
USER netuser
EXPOSE 8000
CMD ["/opt/venv/bin/uvicorn", "app.api:app", "--host", "0.0.0.0", "--port", "8000"]
