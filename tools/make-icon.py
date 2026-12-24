# BuffloZip v26 전용 아이콘 생성기: 보라 배경 + 주황 상자 + 지퍼 + ZIP 배지.
# 사용법: 프로젝트 루트에서 python3 tools/make-icon.py (Pillow 필요)
# 1024 원본(icon-1024.png)과 512/256/128/32 RGBA PNG를 src-tauri/icons/에 만든다.
# 기존 아이콘(크림 배경+네이비 지퍼)은 다른 Bufflo 앱들과 파일이 동일해서
# 앱 메뉴/작업표시줄에서 구별이 안 됐다. 이 아이콘은 색·모양·ZIP 배지로 구별한다.
from PIL import Image, ImageDraw, ImageFont
S = 1024
im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
grad = Image.new("RGBA", (S, S))
px = grad.load()
top, bot = (124, 58, 237), (76, 29, 149)  # 보라 그라데이션
for y in range(S):
    for x in range(0, S, 4):
        t = (x + y) / (2 * S)
        c = tuple(int(top[i] + (bot[i] - top[i]) * t) for i in range(3)) + (255,)
        for dx in range(4):
            px[x + dx, y] = c
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([28, 28, S - 28, S - 28], radius=210, fill=255)
im.paste(grad, (0, 0), mask)
d = ImageDraw.Draw(im)
OUT = (30, 27, 75, 255)
d.rounded_rectangle([28, 28, S - 28, S - 28], radius=210, outline=OUT, width=20)
# 상자 3면 (위/왼쪽/오른쪽)
d.polygon([(200, 350), (512, 225), (824, 350), (512, 475)], fill=(253, 230, 138, 255), outline=OUT, width=18)
d.polygon([(200, 350), (512, 475), (512, 835), (200, 710)], fill=(251, 191, 36, 255), outline=OUT, width=18)
d.polygon([(512, 475), (824, 350), (824, 710), (512, 835)], fill=(245, 158, 11, 255), outline=OUT, width=18)
d.line([(356, 288), (356, 412)], fill=(217, 119, 6, 255), width=12)
d.line([(668, 288), (668, 412)], fill=(217, 119, 6, 255), width=12)
# 지퍼 테이프 + 이빨 (상자 앞 모서리)
d.rectangle([466, 475, 558, 835], fill=(30, 41, 59, 255), outline=OUT, width=10)
for i, y in enumerate(range(500, 690, 48)):
    off = 10 if i % 2 else -10
    d.rounded_rectangle([472 + off, y, 552 + off, y + 28], radius=8,
                        fill=(226, 232, 240, 255), outline=OUT, width=5)
# 지퍼 손잡이 (청록)
d.ellipse([478, 688, 546, 756], outline=(34, 211, 238, 255), width=20)
d.rounded_rectangle([452, 738, 572, 878], radius=42, fill=(34, 211, 238, 255), outline=OUT, width=16)
d.ellipse([488, 782, 536, 830], fill=(30, 41, 59, 255))
# ZIP 배지 (오른쪽 아래)
d.ellipse([688, 688, 948, 948], fill=(15, 118, 110, 255), outline=(255, 255, 255, 255), width=18)
font = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 92)
d.text((818, 818), "ZIP", font=font, fill=(255, 255, 255, 255), anchor="mm")
im.save("src-tauri/icons/icon-1024.png")
for size in (512, 256, 128, 32):
    im.resize((size, size), Image.LANCZOS).save(f"src-tauri/icons/{size}x{size}.png")
print("done: icon-1024 + 512/256/128/32")
