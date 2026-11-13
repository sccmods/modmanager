// d3dxdet.h - deterministic versions of the d3dx10_41 math helpers that Conviction_game.exe and
// Lead3DEngine.dll import.
//
// The real D3DX picks CPU-vendor-specific SSE/3DNow! code paths (D3DXCpuOptimizations) whose fast
// reciprocal square roots differ bit for bit between Intel and AMD, and Wine/Proton ship their own
// d3dx10_41 with different code again. These versions use plain scalar SSE float arithmetic (IEEE,
// identical on every CPU), sqrtf (exact) and the SSE2 CRT transcendentals via detmath::Det1 (fixed MXCSR/CW,
// own argument reduction for large angles).
// Layouts and conventions follow D3DX: row vectors, row-major 4x4 matrices, quaternion (x, y, z, w),
// out may alias any input.
#pragma once
#include <math.h>
#include "detmath.h"

namespace d3dxdet {

struct V3 { float x, y, z; };
struct Q { float x, y, z, w; };
struct M { float m[4][4]; };

#define DXAPI __stdcall

static V3* DXAPI Vec3Normalize(V3* out, const V3* v) {
    float x = v->x, y = v->y, z = v->z;
    float len = sqrtf(x * x + y * y + z * z);
    if (len == 0.0f) { out->x = 0.0f; out->y = 0.0f; out->z = 0.0f; return out; }
    out->x = x / len; out->y = y / len; out->z = z / len;
    return out;
}

static V3* DXAPI Vec3TransformCoord(V3* out, const V3* v, const M* m) {
    float x = v->x, y = v->y, z = v->z;
    float w = x * m->m[0][3] + y * m->m[1][3] + z * m->m[2][3] + m->m[3][3];
    float ox = x * m->m[0][0] + y * m->m[1][0] + z * m->m[2][0] + m->m[3][0];
    float oy = x * m->m[0][1] + y * m->m[1][1] + z * m->m[2][1] + m->m[3][1];
    float oz = x * m->m[0][2] + y * m->m[1][2] + z * m->m[2][2] + m->m[3][2];
    out->x = ox / w; out->y = oy / w; out->z = oz / w;
    return out;
}

static V3* DXAPI Vec3TransformNormal(V3* out, const V3* v, const M* m) {
    float x = v->x, y = v->y, z = v->z;
    float ox = x * m->m[0][0] + y * m->m[1][0] + z * m->m[2][0];
    float oy = x * m->m[0][1] + y * m->m[1][1] + z * m->m[2][1];
    float oz = x * m->m[0][2] + y * m->m[1][2] + z * m->m[2][2];
    out->x = ox; out->y = oy; out->z = oz;
    return out;
}

static M* DXAPI MatrixMultiply(M* out, const M* a, const M* b) {
    M r;
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 4; j++)
            r.m[i][j] = a->m[i][0] * b->m[0][j] + a->m[i][1] * b->m[1][j] +
                        a->m[i][2] * b->m[2][j] + a->m[i][3] * b->m[3][j];
    *out = r;
    return out;
}

static M* DXAPI MatrixTranspose(M* out, const M* a) {
    M r;
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 4; j++)
            r.m[i][j] = a->m[j][i];
    *out = r;
    return out;
}

static M* DXAPI MatrixMultiplyTranspose(M* out, const M* a, const M* b) {
    M r;
    MatrixMultiply(&r, a, b);
    return MatrixTranspose(out, &r);
}

static M* DXAPI MatrixInverse(M* out, float* det, const M* a) {
    const float* s = &a->m[0][0];
    float inv[16];
    inv[0] = s[5] * s[10] * s[15] - s[5] * s[11] * s[14] - s[9] * s[6] * s[15] + s[9] * s[7] * s[14] + s[13] * s[6] * s[11] - s[13] * s[7] * s[10];
    inv[4] = -s[4] * s[10] * s[15] + s[4] * s[11] * s[14] + s[8] * s[6] * s[15] - s[8] * s[7] * s[14] - s[12] * s[6] * s[11] + s[12] * s[7] * s[10];
    inv[8] = s[4] * s[9] * s[15] - s[4] * s[11] * s[13] - s[8] * s[5] * s[15] + s[8] * s[7] * s[13] + s[12] * s[5] * s[11] - s[12] * s[7] * s[9];
    inv[12] = -s[4] * s[9] * s[14] + s[4] * s[10] * s[13] + s[8] * s[5] * s[14] - s[8] * s[6] * s[13] - s[12] * s[5] * s[10] + s[12] * s[6] * s[9];
    inv[1] = -s[1] * s[10] * s[15] + s[1] * s[11] * s[14] + s[9] * s[2] * s[15] - s[9] * s[3] * s[14] - s[13] * s[2] * s[11] + s[13] * s[3] * s[10];
    inv[5] = s[0] * s[10] * s[15] - s[0] * s[11] * s[14] - s[8] * s[2] * s[15] + s[8] * s[3] * s[14] + s[12] * s[2] * s[11] - s[12] * s[3] * s[10];
    inv[9] = -s[0] * s[9] * s[15] + s[0] * s[11] * s[13] + s[8] * s[1] * s[15] - s[8] * s[3] * s[13] - s[12] * s[1] * s[11] + s[12] * s[3] * s[9];
    inv[13] = s[0] * s[9] * s[14] - s[0] * s[10] * s[13] - s[8] * s[1] * s[14] + s[8] * s[2] * s[13] + s[12] * s[1] * s[10] - s[12] * s[2] * s[9];
    inv[2] = s[1] * s[6] * s[15] - s[1] * s[7] * s[14] - s[5] * s[2] * s[15] + s[5] * s[3] * s[14] + s[13] * s[2] * s[7] - s[13] * s[3] * s[6];
    inv[6] = -s[0] * s[6] * s[15] + s[0] * s[7] * s[14] + s[4] * s[2] * s[15] - s[4] * s[3] * s[14] - s[12] * s[2] * s[7] + s[12] * s[3] * s[6];
    inv[10] = s[0] * s[5] * s[15] - s[0] * s[7] * s[13] - s[4] * s[1] * s[15] + s[4] * s[3] * s[13] + s[12] * s[1] * s[7] - s[12] * s[3] * s[5];
    inv[14] = -s[0] * s[5] * s[14] + s[0] * s[6] * s[13] + s[4] * s[1] * s[14] - s[4] * s[2] * s[13] - s[12] * s[1] * s[6] + s[12] * s[2] * s[5];
    inv[3] = -s[1] * s[6] * s[11] + s[1] * s[7] * s[10] + s[5] * s[2] * s[11] - s[5] * s[3] * s[10] - s[9] * s[2] * s[7] + s[9] * s[3] * s[6];
    inv[7] = s[0] * s[6] * s[11] - s[0] * s[7] * s[10] - s[4] * s[2] * s[11] + s[4] * s[3] * s[10] + s[8] * s[2] * s[7] - s[8] * s[3] * s[6];
    inv[11] = -s[0] * s[5] * s[11] + s[0] * s[7] * s[9] + s[4] * s[1] * s[11] - s[4] * s[3] * s[9] - s[8] * s[1] * s[7] + s[8] * s[3] * s[5];
    inv[15] = s[0] * s[5] * s[10] - s[0] * s[6] * s[9] - s[4] * s[1] * s[10] + s[4] * s[2] * s[9] + s[8] * s[1] * s[6] - s[8] * s[2] * s[5];
    float d = s[0] * inv[0] + s[1] * inv[4] + s[2] * inv[8] + s[3] * inv[12];
    if (det) *det = d;
    if (d == 0.0f) return nullptr;
    float id = 1.0f / d;
    float* o = &out->m[0][0];
    for (int i = 0; i < 16; i++) o[i] = inv[i] * id;
    return out;
}

static M* DXAPI MatrixScaling(M* out, float sx, float sy, float sz) {
    M r = {};
    r.m[0][0] = sx; r.m[1][1] = sy; r.m[2][2] = sz; r.m[3][3] = 1.0f;
    *out = r;
    return out;
}

static M* DXAPI MatrixRotationQuaternion(M* out, const Q* q) {
    float x = q->x, y = q->y, z = q->z, w = q->w;
    M r = {};
    r.m[0][0] = 1.0f - 2.0f * (y * y + z * z);
    r.m[0][1] = 2.0f * (x * y + z * w);
    r.m[0][2] = 2.0f * (x * z - y * w);
    r.m[1][0] = 2.0f * (x * y - z * w);
    r.m[1][1] = 1.0f - 2.0f * (x * x + z * z);
    r.m[1][2] = 2.0f * (y * z + x * w);
    r.m[2][0] = 2.0f * (x * z + y * w);
    r.m[2][1] = 2.0f * (y * z - x * w);
    r.m[2][2] = 1.0f - 2.0f * (x * x + y * y);
    r.m[3][3] = 1.0f;
    *out = r;
    return out;
}

static Q* DXAPI QuaternionRotationMatrix(Q* out, const M* m) {
    float trace = m->m[0][0] + m->m[1][1] + m->m[2][2] + 1.0f;
    Q r;
    if (trace > 1.0f) {
        float s = 2.0f * sqrtf(trace);
        r.x = (m->m[1][2] - m->m[2][1]) / s;
        r.y = (m->m[2][0] - m->m[0][2]) / s;
        r.z = (m->m[0][1] - m->m[1][0]) / s;
        r.w = 0.25f * s;
    } else {
        int maxi = 0;
        for (int i = 1; i < 3; i++)
            if (m->m[i][i] > m->m[maxi][maxi]) maxi = i;
        float s;
        switch (maxi) {
        case 0:
            s = 2.0f * sqrtf(1.0f + m->m[0][0] - m->m[1][1] - m->m[2][2]);
            r.x = 0.25f * s;
            r.y = (m->m[0][1] + m->m[1][0]) / s;
            r.z = (m->m[0][2] + m->m[2][0]) / s;
            r.w = (m->m[1][2] - m->m[2][1]) / s;
            break;
        case 1:
            s = 2.0f * sqrtf(1.0f + m->m[1][1] - m->m[0][0] - m->m[2][2]);
            r.x = (m->m[0][1] + m->m[1][0]) / s;
            r.y = 0.25f * s;
            r.z = (m->m[1][2] + m->m[2][1]) / s;
            r.w = (m->m[2][0] - m->m[0][2]) / s;
            break;
        default:
            s = 2.0f * sqrtf(1.0f + m->m[2][2] - m->m[0][0] - m->m[1][1]);
            r.x = (m->m[0][2] + m->m[2][0]) / s;
            r.y = (m->m[1][2] + m->m[2][1]) / s;
            r.z = 0.25f * s;
            r.w = (m->m[0][1] - m->m[1][0]) / s;
            break;
        }
    }
    *out = r;
    return out;
}

// D3DX order: the result is the rotation q1 followed by q2 (= q2 * q1 in Hamilton notation).
static Q* DXAPI QuaternionMultiply(Q* out, const Q* a, const Q* b) {
    Q r;
    r.x = b->w * a->x + b->x * a->w + b->y * a->z - b->z * a->y;
    r.y = b->w * a->y - b->x * a->z + b->y * a->w + b->z * a->x;
    r.z = b->w * a->z + b->x * a->y - b->y * a->x + b->z * a->w;
    r.w = b->w * a->w - b->x * a->x - b->y * a->y - b->z * a->z;
    *out = r;
    return out;
}

static Q* DXAPI QuaternionInverse(Q* out, const Q* q) {
    float n = q->x * q->x + q->y * q->y + q->z * q->z + q->w * q->w;
    Q r;
    r.x = -q->x / n; r.y = -q->y / n; r.z = -q->z / n; r.w = q->w / n;
    *out = r;
    return out;
}

static Q* DXAPI QuaternionRotationAxis(Q* out, const V3* v, float angle) {
    V3 n;
    Vec3Normalize(&n, v);
    double h = (double)angle * 0.5;
    float s = (float)detmath::Det1(detmath::DSin, h), c = (float)detmath::Det1(detmath::DCos, h);
    out->x = n.x * s; out->y = n.y * s; out->z = n.z * s; out->w = c;
    return out;
}

static Q* DXAPI QuaternionRotationYawPitchRoll(Q* out, float yaw, float pitch, float roll) {
    using detmath::Det1; using detmath::DSin; using detmath::DCos;
    float sy = (float)Det1(DSin, (double)yaw * 0.5), cy = (float)Det1(DCos, (double)yaw * 0.5);
    float sp = (float)Det1(DSin, (double)pitch * 0.5), cp = (float)Det1(DCos, (double)pitch * 0.5);
    float sr = (float)Det1(DSin, (double)roll * 0.5), cr = (float)Det1(DCos, (double)roll * 0.5);
    Q r;
    r.x = sy * cp * sr + cy * sp * cr;
    r.y = sy * cp * cr - cy * sp * sr;
    r.z = cy * cp * sr - sy * sp * cr;
    r.w = cy * cp * cr + sy * sp * sr;
    *out = r;
    return out;
}

static Q* DXAPI QuaternionSlerp(Q* out, const Q* a, const Q* b, float t) {
    float eps = 1.0f;
    float k0 = 1.0f - t, k1 = t;
    float dot = a->x * b->x + a->y * b->y + a->z * b->z + a->w * b->w;
    if (dot < 0.0f) { eps = -1.0f; dot = -dot; }
    if (1.0f - dot > 0.001f) {
        using detmath::Det1; using detmath::DSin;
        double theta = Det1(detmath::DAcos, (double)dot);
        double st = Det1(DSin, theta);
        k0 = (float)(Det1(DSin, theta * (double)k0) / st);
        k1 = (float)(Det1(DSin, theta * (double)k1) / st);
    }
    k1 *= eps;
    Q r;
    r.x = k0 * a->x + k1 * b->x;
    r.y = k0 * a->y + k1 * b->y;
    r.z = k0 * a->z + k1 * b->z;
    r.w = k0 * a->w + k1 * b->w;
    *out = r;
    return out;
}

static M* DXAPI MatrixLookAtRH(M* out, const V3* eye, const V3* at, const V3* up) {
    V3 z = { eye->x - at->x, eye->y - at->y, eye->z - at->z };
    Vec3Normalize(&z, &z);
    V3 x = { up->y * z.z - up->z * z.y, up->z * z.x - up->x * z.z, up->x * z.y - up->y * z.x };
    Vec3Normalize(&x, &x);
    V3 y = { z.y * x.z - z.z * x.y, z.z * x.x - z.x * x.z, z.x * x.y - z.y * x.x };
    M r = {};
    r.m[0][0] = x.x; r.m[1][0] = x.y; r.m[2][0] = x.z;
    r.m[0][1] = y.x; r.m[1][1] = y.y; r.m[2][1] = y.z;
    r.m[0][2] = z.x; r.m[1][2] = z.y; r.m[2][2] = z.z;
    r.m[3][0] = -(x.x * eye->x + x.y * eye->y + x.z * eye->z);
    r.m[3][1] = -(y.x * eye->x + y.y * eye->y + y.z * eye->z);
    r.m[3][2] = -(z.x * eye->x + z.y * eye->y + z.z * eye->z);
    r.m[3][3] = 1.0f;
    *out = r;
    return out;
}

static M* DXAPI MatrixPerspectiveRH(M* out, float w, float h, float zn, float zf) {
    M r = {};
    r.m[0][0] = 2.0f * zn / w;
    r.m[1][1] = 2.0f * zn / h;
    r.m[2][2] = zf / (zn - zf);
    r.m[2][3] = -1.0f;
    r.m[3][2] = (zn * zf) / (zn - zf);
    *out = r;
    return out;
}

static M* DXAPI MatrixPerspectiveOffCenterRH(M* out, float l, float rr, float b, float t, float zn, float zf) {
    M r = {};
    r.m[0][0] = 2.0f * zn / (rr - l);
    r.m[1][1] = 2.0f * zn / (t - b);
    r.m[2][0] = (l + rr) / (rr - l);
    r.m[2][1] = (t + b) / (t - b);
    r.m[2][2] = zf / (zn - zf);
    r.m[2][3] = -1.0f;
    r.m[3][2] = (zn * zf) / (zn - zf);
    *out = r;
    return out;
}

static M* DXAPI MatrixOrthoRH(M* out, float w, float h, float zn, float zf) {
    M r = {};
    r.m[0][0] = 2.0f / w;
    r.m[1][1] = 2.0f / h;
    r.m[2][2] = 1.0f / (zn - zf);
    r.m[3][2] = zn / (zn - zf);
    r.m[3][3] = 1.0f;
    *out = r;
    return out;
}

struct Fn { const char* name; void* fn; };
static const Fn kFns[] = {
    {"D3DXVec3Normalize", (void*)Vec3Normalize},
    {"D3DXVec3TransformCoord", (void*)Vec3TransformCoord},
    {"D3DXVec3TransformNormal", (void*)Vec3TransformNormal},
    {"D3DXMatrixMultiply", (void*)MatrixMultiply},
    {"D3DXMatrixTranspose", (void*)MatrixTranspose},
    {"D3DXMatrixMultiplyTranspose", (void*)MatrixMultiplyTranspose},
    {"D3DXMatrixInverse", (void*)MatrixInverse},
    {"D3DXMatrixScaling", (void*)MatrixScaling},
    {"D3DXMatrixRotationQuaternion", (void*)MatrixRotationQuaternion},
    {"D3DXQuaternionRotationMatrix", (void*)QuaternionRotationMatrix},
    {"D3DXQuaternionMultiply", (void*)QuaternionMultiply},
    {"D3DXQuaternionInverse", (void*)QuaternionInverse},
    {"D3DXQuaternionRotationAxis", (void*)QuaternionRotationAxis},
    {"D3DXQuaternionRotationYawPitchRoll", (void*)QuaternionRotationYawPitchRoll},
    {"D3DXQuaternionSlerp", (void*)QuaternionSlerp},
    {"D3DXMatrixLookAtRH", (void*)MatrixLookAtRH},
    {"D3DXMatrixPerspectiveRH", (void*)MatrixPerspectiveRH},
    {"D3DXMatrixPerspectiveOffCenterRH", (void*)MatrixPerspectiveOffCenterRH},
    {"D3DXMatrixOrthoRH", (void*)MatrixOrthoRH},
};
static const int kFnCount = sizeof(kFns) / sizeof(kFns[0]);

} // namespace d3dxdet
