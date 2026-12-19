import hashlib
with open('reviews.json', 'rb') as f:
    print('reviews.json SHA256:', hashlib.sha256(f.read()).hexdigest())