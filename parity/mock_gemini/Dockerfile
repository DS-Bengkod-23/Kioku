FROM python:3.11-slim
WORKDIR /srv
RUN pip install --no-cache-dir fastapi==0.115.12 "uvicorn==0.34.3"
COPY mock_gemini/app.py .
COPY oracle/google_test_cert.pem .
EXPOSE 8090
CMD ["uvicorn", "app:app", "--host", "0.0.0.0", "--port", "8090"]
