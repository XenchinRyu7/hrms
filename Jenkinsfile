pipeline {
    agent {
        kubernetes {
            yaml '''
apiVersion: v1
kind: Pod
spec:
  containers:
    - name: kaniko-auth
      image: gcr.io/kaniko-project/executor:debug
      command: [sleep]
      args: [99d]
      volumeMounts:
        - name: kaniko-cache
          mountPath: /cache
    - name: kaniko-core-hr
      image: gcr.io/kaniko-project/executor:debug
      command: [sleep]
      args: [99d]
      volumeMounts:
        - name: kaniko-cache
          mountPath: /cache
    - name: kaniko-workforce
      image: gcr.io/kaniko-project/executor:debug
      command: [sleep]
      args: [99d]
      volumeMounts:
        - name: kaniko-cache
          mountPath: /cache
    - name: kaniko-payroll
      image: gcr.io/kaniko-project/executor:debug
      command: [sleep]
      args: [99d]
      volumeMounts:
        - name: kaniko-cache
          mountPath: /cache
    - name: kaniko-audit
      image: gcr.io/kaniko-project/executor:debug
      command: [sleep]
      args: [99d]
      volumeMounts:
        - name: kaniko-cache
          mountPath: /cache
    - name: kaniko-frontend
      image: gcr.io/kaniko-project/executor:debug
      command: [sleep]
      args: [99d]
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
        REGISTRY         = "ghcr.io"
        REPO_OWNER       = "xenchinryu7"
        GIT_REPO_URL     = "https://github.com/XenchinRyu7/hrms.git"
        TARGET_BRANCH    = "microservices"
        CARGO_BUILD_JOBS = "2"
    }

    stages {
        stage('Prepare Metadata') {
            steps {
                script {
                    env.SHORT_SHA = sh(script: "git rev-parse --short HEAD", returnStdout: true).trim()
                    env.IMAGE_TAG = "${env.BUILD_NUMBER}-${env.SHORT_SHA}"
                }
                echo "Building Microservices Snapshot Tag with Kaniko + cargo-chef: ${env.IMAGE_TAG}"
            }
        }

        stage('Build Batch 1 (auth-svc, core-hr-svc, frontend)') {
            parallel {
                stage('auth-svc') {
                    steps {
                        container('kaniko-auth') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker /cache/auth-svc
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json
                                    /kaniko/executor \
                                        --context "${WORKSPACE}/services" \
                                        --dockerfile "${WORKSPACE}/services/Dockerfile" \
                                        --build-arg SERVICE_NAME=auth-svc \
                                        --build-arg CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS} \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-auth-svc:${IMAGE_TAG}" \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-auth-svc:latest" \
                                        --cache=true --cache-dir=/cache/auth-svc
                                '''
                            }
                        }
                    }
                }
                stage('core-hr-svc') {
                    steps {
                        container('kaniko-core-hr') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker /cache/core-hr-svc
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json
                                    /kaniko/executor \
                                        --context "${WORKSPACE}/services" \
                                        --dockerfile "${WORKSPACE}/services/Dockerfile" \
                                        --build-arg SERVICE_NAME=core-hr-svc \
                                        --build-arg CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS} \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-core-hr-svc:${IMAGE_TAG}" \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-core-hr-svc:latest" \
                                        --cache=true --cache-dir=/cache/core-hr-svc
                                '''
                            }
                        }
                    }
                }
                stage('frontend') {
                    steps {
                        container('kaniko-frontend') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker /cache/frontend
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json
                                    /kaniko/executor \
                                        --context "${WORKSPACE}/frontend" \
                                        --dockerfile "${WORKSPACE}/frontend/Dockerfile" \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-frontend:${IMAGE_TAG}" \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-frontend:latest" \
                                        --cache=true --cache-dir=/cache/frontend
                                '''
                            }
                        }
                    }
                }
            }
        }

        stage('Build Batch 2 (workforce-svc, payroll-svc, audit-svc)') {
            parallel {
                stage('workforce-svc') {
                    steps {
                        container('kaniko-workforce') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker /cache/workforce-svc
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json
                                    /kaniko/executor \
                                        --context "${WORKSPACE}/services" \
                                        --dockerfile "${WORKSPACE}/services/Dockerfile" \
                                        --build-arg SERVICE_NAME=workforce-svc \
                                        --build-arg CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS} \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-workforce-svc:${IMAGE_TAG}" \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-workforce-svc:latest" \
                                        --cache=true --cache-dir=/cache/workforce-svc
                                '''
                            }
                        }
                    }
                }
                stage('payroll-svc') {
                    steps {
                        container('kaniko-payroll') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker /cache/payroll-svc
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json
                                    /kaniko/executor \
                                        --context "${WORKSPACE}/services" \
                                        --dockerfile "${WORKSPACE}/services/Dockerfile" \
                                        --build-arg SERVICE_NAME=payroll-svc \
                                        --build-arg CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS} \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-payroll-svc:${IMAGE_TAG}" \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-payroll-svc:latest" \
                                        --cache=true --cache-dir=/cache/payroll-svc
                                '''
                            }
                        }
                    }
                }
                stage('audit-svc') {
                    steps {
                        container('kaniko-audit') {
                            withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                                sh '''
                                    mkdir -p /kaniko/.docker /cache/audit-svc
                                    AUTH_B64=$(printf "%s:%s" "$REG_USER" "$REG_PASS" | base64 | tr -d '\n')
                                    printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH_B64" > /kaniko/.docker/config.json
                                    /kaniko/executor \
                                        --context "${WORKSPACE}/services" \
                                        --dockerfile "${WORKSPACE}/services/Dockerfile" \
                                        --build-arg SERVICE_NAME=audit-svc \
                                        --build-arg CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS} \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-audit-svc:${IMAGE_TAG}" \
                                        --destination "${REGISTRY}/${REPO_OWNER}/hrms-audit-svc:latest" \
                                        --cache=true --cache-dir=/cache/audit-svc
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

                        for svc in auth-svc core-hr-svc workforce-svc payroll-svc audit-svc frontend; do
                            sed -i "s|image: ${REGISTRY}/${REPO_OWNER}/hrms-${svc}:.*|image: ${REGISTRY}/${REPO_OWNER}/hrms-${svc}:${IMAGE_TAG}|g" k8s-microservices/services.yaml
                        done

                        git add k8s-microservices/services.yaml
                        git diff --staged --quiet || (
                            git commit -m "ci(gitops): bump microservices image tags to ${IMAGE_TAG} [skip ci]"
                            git push https://${GIT_USER}:${GIT_PASS}@github.com/XenchinRyu7/hrms.git HEAD:${TARGET_BRANCH}
                        )
                    '''
                }
            }
        }
    }
}
