from PIL import Image


def measure(path):
    image = Image.open(path).convert('RGB')
    width, height = image.size
    points = set()
    for y in range(height - 68, height - 12):
        for x in range(width):
            if sum(image.getpixel((x, y))) > 195:
                points.add((x, y))
    controls = []
    while points:
        first = points.pop()
        queue = [first]
        left = right = first[0]
        top = bottom = first[1]
        for x, y in queue:
            left, right = min(left, x), max(right, x)
            top, bottom = min(top, y), max(bottom, y)
            for dx, dy in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)]:
                point = (x + dx, y + dy)
                if point in points:
                    points.remove(point)
                    queue.append(point)
        w, h = right - left + 1, bottom - top + 1
        if w > 70 and 22 <= h <= 26:
            controls.append((left, top, w, h))
    controls.sort()
    assert len(controls) == 4, controls
    assert [(w,h) for _,_,w,h in controls] == [(90,24),(90,24),(110,24),(110,24)], controls
    assert controls[3][0] - controls[2][0] - controls[2][2] > 50, controls
    assert len({y for _, y, _, _ in controls}) == 1, controls
    return controls
