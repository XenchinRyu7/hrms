pipeline {
    agent {
        kubernetes {
            yaml '''
apiVersion: v1
kind: Pod
spec:
  containers:
    - name: kaniko-backend
      image: gcr.io/kaniko-project/executor:debug
      command:
        - sleep
      args:
        - 99d
      volumeMounts:
        - name: kaniko-cache
          mountPath: /cache
    - name: kaniko-frontend
      image: gcr.io/kaniko-project/executor:debug
      command:
        - sleep
      args:
        - 99d
      volumeMounts:
        - name: kaniko-cache
          mountPath: /cache
  volumes:
    - name: kaniko-cache
      persistentVolumeClaim:
        claimName: jenkins-build-cache
'''
        }
    }

    environment {
        REGISTRY       = "ghcr.io"
        REPO_OWNER     = "xenchinryu7"
        BACKEND_IMAGE  = "${REGISTRY}/${REPO_OWNER}/hrms-backend"
        FRONTEND_IMAGE = "${REGISTRY}/${REPO_OWNER}/hrms-frontend"
        GIT_REPO_URL   = "https://github.com/XenchinRyu7/hrms.git"
        TARGET_BRANCH  = "monolith"
    }

    stages {
        stage('Prepare Metadata') {
            steps {
                script {
                    env.SHORT_SHA = sh(script: "git rev-parse --short HEAD", returnStdout: true).trim()
                    env.IMAGE_TAG = "${env.BUILD_NUMBER}-${env.SHORT_SHA}"
                }
                echo "Building Monolith Snapshot Tag with Kaniko: ${env.IMAGE_TAG}"
            }
        }

        stage('Build & Push Images (Parallel)') {
            parallel {
                stage('Backend Image') {
                    steps {
                        container('kaniko-backend') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json

                                    /kaniko/executor \
                                        --context "${WORKSPACE}/backend" \
                                        --dockerfile "${WORKSPACE}/backend/Dockerfile" \
                                        --destination "${BACKEND_IMAGE}:${IMAGE_TAG}" \
                                        --destination "${BACKEND_IMAGE}:latest" \
                                        --cache=true \
                                        --cache-dir=/cache/backend \
                                        --single-snapshot
                                '''
                            }
                        }
                    }
                }

                stage('Frontend Image') {
                    steps {
                        container('kaniko-frontend') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json

                                    /kaniko/executor \
                                        --context "${WORKSPACE}/frontend" \
                                        --dockerfile "${WORKSPACE}/frontend/Dockerfile" \
                                        --destination "${FRONTEND_IMAGE}:${IMAGE_TAG}" \
                                        --destination "${FRONTEND_IMAGE}:latest" \
                                        --cache=true \
                                        --cache-dir=/cache/frontend \
                                        --single-snapshot
                                '''
                            }
                        }
                    }
                }
            }
        }

        stage('Update GitOps Manifests') {
            when {
                expression {
                    def msg = sh(script: "git log -1 --pretty=%B", returnStdout: true).trim()
                    return !msg.contains("[skip ci]")
                }
            }
            steps {
                withCredentials([usernamePassword(credentialsId: 'github-credentials', usernameVariable: 'GIT_USER', passwordVariable: 'GIT_PASS')]) {
                    sh '''
                        git config user.name "Jenkins CI"
                        git config user.email "jenkins@ethereal.local"

                        sed -i "s|image: ${BACKEND_IMAGE}:.*|image: ${BACKEND_IMAGE}:${IMAGE_TAG}|g" k8s/backend.yaml
                        sed -i "s|image: ${FRONTEND_IMAGE}:.*|image: ${FRONTEND_IMAGE}:${IMAGE_TAG}|g" k8s/frontend.yaml

                        git add k8s/backend.yaml k8s/frontend.yaml
                        git diff --staged --quiet || (
                            git commit -m "ci(gitops): bump monolith image tags to ${IMAGE_TAG} [skip ci]"
                            git push "https://${GIT_USER}:${GIT_PASS}@github.com/XenchinRyu7/hrms.git" "HEAD:${TARGET_BRANCH}"
                        )
                    '''
                }
            }
        }
    }

    post {
        success {
            echo "Kaniko build & GitOps update complete. Argo CD will sync ${TARGET_BRANCH} to RKE."
        }
    }
}